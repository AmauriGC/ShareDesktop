use std::{ffi::c_int, num::NonZeroUsize};

use openh264::{
    OpenH264API,
    decoder::{Decoder as RawDecoder, DecoderConfig, Flush},
    encoder::{
        BitRate, Encoder as RawEncoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod,
        Profile, RateControlMode, UsageType, VuiConfig,
    },
    formats::{YUVSlices, YUVSource},
};
use openh264_sys2::{ENCODER_OPTION_TRACE_LEVEL, WELS_LOG_QUIET};

use crate::{Decoder, Encoded, Encoder, I420Frame, VideoError, check_size};

/// Cuadros entre dos cuadros clave si nadie pide uno antes: un minuto a 60 por segundo.
/// Pesan mucho más que los demás. TCP no pierde cuadros y el receptor pide uno cuando
/// lo necesita, así que solo sirven de último recurso.
pub const KEYFRAME_INTERVAL: u32 = 3600;
const BITRATE_720P: u32 = 10_000_000;
const BITRATE_1080P: u32 = 20_000_000;
/// Más hilos dejan menos núcleos para el resto y parten la imagen en más porciones.
const MAX_THREADS: usize = 4;
/// OpenH264 solo reparte el trabajo si se limita el tamaño de cada porción.
const MAX_SLICE_BYTES: u32 = 20_000;

impl From<openh264::Error> for VideoError {
    fn from(error: openh264::Error) -> Self {
        Self::Codec(error.to_string())
    }
}

/// Bits por segundo para ese tamaño de imagen.
pub fn default_bitrate(width: usize, height: usize) -> u32 {
    if width * height > 1280 * 720 {
        BITRATE_1080P
    } else {
        BITRATE_720P
    }
}

/// Tipo de imagen para el que se ajusta el codificador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Content {
    #[default]
    Camera,
    Screen,
}

/// Codificador por software.
pub struct OpenH264Encoder {
    raw: RawEncoder,
    config: EncoderConfig,
    size: (usize, usize),
    started: bool,
    keyframe_requested: bool,
}

impl OpenH264Encoder {
    /// Elige los hilos según el contenido, con lo medido en el ejemplo
    /// `comparar_modos`: 4 para la pantalla, o los núcleos que haya si son menos, y
    /// uno para la cámara, donde con 4 el texto que se mueve rápido pierde nitidez.
    pub fn new(
        width: usize,
        height: usize,
        frames_per_second: f32,
        content: Content,
    ) -> Result<Self, VideoError> {
        let threads = match content {
            Content::Camera => 1,
            Content::Screen => std::thread::available_parallelism().map_or(1, NonZeroUsize::get),
        };
        Self::with_threads(width, height, frames_per_second, content, threads)
    }

    /// Muestra en la consola todo lo que OpenH264 cuenta. Hay que llamarla antes de
    /// codificar.
    pub fn with_diagnostics(mut self) -> Result<Self, VideoError> {
        self.raw =
            RawEncoder::with_api_config(OpenH264API::from_source(), self.config.debug(true))?;
        Ok(self)
    }

    /// Cambia los bits por segundo que se intentan no superar. Hay que llamarla antes
    /// de codificar.
    pub fn with_bitrate(mut self, bits_per_second: u32) -> Result<Self, VideoError> {
        self.config = self.config.bitrate(BitRate::from_bps(bits_per_second));
        self.raw = RawEncoder::with_api_config(OpenH264API::from_source(), self.config)?;
        silence(&mut self.raw)?;
        Ok(self)
    }

    /// Como `new`, con un número de hilos entre 1 y 4. Sirve para comparar.
    pub fn with_threads(
        width: usize,
        height: usize,
        frames_per_second: f32,
        content: Content,
        threads: usize,
    ) -> Result<Self, VideoError> {
        check_size(width, height)?;
        let bitrate = default_bitrate(width, height);
        // El perfil Baseline no tiene cuadros B, que obligarían a retener imágenes.
        let threads = threads.clamp(1, MAX_THREADS) as u16;
        let camera = content == Content::Camera;
        let mut config = EncoderConfig::new()
            .usage_type(match content {
                Content::Camera => UsageType::CameraVideoRealTime,
                Content::Screen => UsageType::ScreenContentRealTime,
            })
            .profile(Profile::Baseline)
            .rate_control_mode(RateControlMode::Bitrate)
            .bitrate(BitRate::from_bps(bitrate))
            .max_frame_rate(FrameRate::from_hz(frames_per_second))
            .intra_frame_period(IntraFramePeriod::from_num_frames(KEYFRAME_INTERVAL))
            .skip_frames(false)
            // Con ella inserta cuadros clave por su cuenta, que pesan mucho más. El modo
            // pantalla la exige, y no admite las otras dos. OpenH264 lo corrige solo,
            // pero con un aviso en la consola por cada una.
            .scene_change_detect(!camera)
            .adaptive_quantization(camera)
            .background_detection(camera)
            .num_threads(threads)
            .vui(VuiConfig::bt709());
        if threads > 1 {
            config = config.max_slice_len(MAX_SLICE_BYTES);
        }
        let mut raw = RawEncoder::with_api_config(OpenH264API::from_source(), config)?;
        silence(&mut raw)?;
        Ok(Self {
            raw,
            config,
            size: (width, height),
            started: false,
            keyframe_requested: false,
        })
    }
}

/// Calla los avisos que OpenH264 escribe en la consola mientras se inicia. La
/// configuración solo los apaga después, cuando ya salieron.
#[allow(unsafe_code)]
fn silence(raw: &mut RawEncoder) -> Result<(), VideoError> {
    let mut level: c_int = WELS_LOG_QUIET;
    // SAFETY: `raw` ya creó su codificador y es la única referencia a él. OpenH264
    // admite esta opción antes de iniciarse, lee un `int` de `level`, que vive más que
    // la llamada, y no guarda el puntero. El nivel de avisos no afecta al video.
    let result = unsafe {
        raw.raw_api()
            .set_option(ENCODER_OPTION_TRACE_LEVEL, (&raw mut level).cast())
    };
    if result == 0 {
        Ok(())
    } else {
        Err(VideoError::Codec(format!(
            "no se pudieron silenciar los avisos: {result}"
        )))
    }
}

impl Encoder for OpenH264Encoder {
    fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
        out.clear();
        let (width, height) = (frame.width(), frame.height());
        if (width, height) != self.size {
            return Err(VideoError::WrongSize {
                expected: self.size,
                actual: (width, height),
            });
        }
        // El primer cuadro ya es clave, y antes de él no se puede pedir otro.
        if self.keyframe_requested && self.started {
            self.raw.force_intra_frame();
        }
        let planes = frame.planes();
        let source = YUVSlices::new(
            (planes.y, planes.u, planes.v),
            (width, height),
            (width, width / 2, width / 2),
        );
        let encoded = self.raw.encode(&source)?;
        self.started = true;
        encoded.write_vec(out);
        let keyframe = match encoded.frame_type() {
            FrameType::Skip | FrameType::Invalid => return Ok(Encoded::Skipped),
            _ if out.is_empty() => return Ok(Encoded::Skipped),
            frame_type => frame_type == FrameType::IDR,
        };
        if keyframe {
            self.keyframe_requested = false;
        }
        Ok(Encoded::Frame { keyframe })
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }
}

/// Decodificador por software. Solo acepta imágenes del tamaño acordado.
pub struct OpenH264Decoder {
    raw: RawDecoder,
    size: (usize, usize),
}

impl OpenH264Decoder {
    pub fn new(width: usize, height: usize) -> Result<Self, VideoError> {
        check_size(width, height)?;
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        Ok(Self {
            raw: RawDecoder::with_api_config(OpenH264API::from_source(), config)?,
            size: (width, height),
        })
    }
}

impl Decoder for OpenH264Decoder {
    fn decode(&mut self, data: &[u8], out: &mut I420Frame) -> Result<bool, VideoError> {
        if data.is_empty() {
            return Ok(false);
        }
        let Some(image) = self.raw.decode(data)? else {
            return Ok(false);
        };
        let (width, height) = self.size;
        if image.dimensions() != self.size {
            return Err(VideoError::WrongSize {
                expected: self.size,
                actual: image.dimensions(),
            });
        }
        out.resize(width, height)?;
        let (stride_y, stride_u, stride_v) = image.strides();
        let planes = out.planes_mut();
        copy_plane(planes.y, image.y(), width, stride_y);
        copy_plane(planes.u, image.u(), width / 2, stride_u);
        copy_plane(planes.v, image.v(), width / 2, stride_v);
        Ok(true)
    }
}

/// Copia un plano sin el relleno que el decodificador deja en cada fila.
fn copy_plane(target: &mut [u8], source: &[u8], width: usize, stride: usize) {
    for (target, source) in target
        .chunks_exact_mut(width)
        .zip(source.chunks(stride.max(width)))
    {
        if let Some(source) = source.get(..width) {
            target.copy_from_slice(source);
        }
    }
}
