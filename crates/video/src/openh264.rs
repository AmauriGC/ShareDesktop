use openh264::{
    OpenH264API,
    decoder::{Decoder as RawDecoder, DecoderConfig, Flush},
    encoder::{
        BitRate, Encoder as RawEncoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod,
        Profile, RateControlMode, UsageType, VuiConfig,
    },
    formats::{YUVSlices, YUVSource},
};

use crate::{Decoder, Encoded, Encoder, I420Frame, VideoError, check_size};

const KEYFRAME_INTERVAL: u32 = 60;
const BITRATE_720P: u32 = 10_000_000;
const BITRATE_1080P: u32 = 20_000_000;

impl From<openh264::Error> for VideoError {
    fn from(error: openh264::Error) -> Self {
        Self::Codec(error.to_string())
    }
}

/// Codificador por software.
pub struct OpenH264Encoder {
    raw: RawEncoder,
    size: (usize, usize),
    started: bool,
    keyframe_requested: bool,
}

impl OpenH264Encoder {
    pub fn new(width: usize, height: usize, frames_per_second: f32) -> Result<Self, VideoError> {
        check_size(width, height)?;
        let bitrate = if width * height > 1280 * 720 {
            BITRATE_1080P
        } else {
            BITRATE_720P
        };
        // El perfil Baseline no tiene cuadros B, que obligarían a retener imágenes.
        let config = EncoderConfig::new()
            .usage_type(UsageType::CameraVideoRealTime)
            .profile(Profile::Baseline)
            .rate_control_mode(RateControlMode::Bitrate)
            .bitrate(BitRate::from_bps(bitrate))
            .max_frame_rate(FrameRate::from_hz(frames_per_second))
            .intra_frame_period(IntraFramePeriod::from_num_frames(KEYFRAME_INTERVAL))
            .skip_frames(false)
            // Si no, inserta cuadros clave por su cuenta, que pesan mucho más.
            .scene_change_detect(false)
            .vui(VuiConfig::bt709());
        Ok(Self {
            raw: RawEncoder::with_api_config(OpenH264API::from_source(), config)?,
            size: (width, height),
            started: false,
            keyframe_requested: false,
        })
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
