//! Llamadas a Media Foundation. Todo ocurre en el hilo que creó el `Transform`.

use std::{mem::ManuallyDrop, ptr, slice};

use sharedesktop_video::EncoderSettings;
use windows::{
    Win32::{
        Media::{MediaFoundation::*, timeBeginPeriod, timeEndPeriod},
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Variant::VARIANT,
        },
    },
    core::{GUID, Interface, PWSTR, Result as WinResult},
};

use crate::sps::declare_bt709;

/// Unidades de 100 ns en un segundo.
const TICKS: i64 = 10_000_000;
/// Avisos seguidos que se atienden por cuadro antes de darlo por perdido.
const MAX_EVENTS: usize = 64;
/// Tipos de unidad NAL de H.264.
const NAL_IDR: u8 = 5;
const NAL_SPS: u8 = 7;
/// Precisión del temporizador, en ms. El codificador de Intel espera a la GPU con
/// pausas cortas: con la precisión normal, de unos 15 ms, el p99 pasa de 12 a 27 ms.
const TIMER_MS: u32 = 1;
/// Nitidez a partir de la cual no se gastan más datos. Sin este tope, un cuadro clave
/// con texto pesa el doble y con la pantalla casi quieta se llena todo el ancho de banda.
const MIN_QP: u32 = 24;

/// Codificador por hardware ya configurado.
pub struct Transform {
    // El orden importa: los objetos se liberan antes de cerrar Media Foundation.
    raw: IMFTransform,
    events: Option<IMFMediaEventGenerator>,
    codec: ICodecAPI,
    activate: IMFActivate,
    _media: Media,
    name: String,
    frame_ticks: i64,
    time: i64,
    /// Imágenes que el codificador ya pidió.
    wanted: usize,
    provides_samples: bool,
    output_bytes: u32,
    /// SPS y PPS, por si no vienen en cada cuadro clave.
    header: Vec<u8>,
}

/// COM y Media Foundation iniciados en este hilo.
struct Media;

impl Media {
    fn start() -> WinResult<Self> {
        // SAFETY: inicia COM en este hilo, que no lo usaba. Se compensa en `drop`.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        // SAFETY: no recibe punteros. Se compensa en `drop`.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            // SAFETY: compensa el `CoInitializeEx` de arriba, en el mismo hilo.
            unsafe { CoUninitialize() };
            return Err(error);
        }
        // SAFETY: no recibe punteros. Se compensa en `drop` y solo afecta a este programa.
        unsafe { timeBeginPeriod(TIMER_MS) };
        Ok(Self)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: compensa `timeBeginPeriod`, con el mismo valor.
        unsafe { timeEndPeriod(TIMER_MS) };
        // SAFETY: compensa `MFStartup`. Los objetos de este hilo ya se liberaron.
        let _ = unsafe { MFShutdown() };
        // SAFETY: compensa `CoInitializeEx`, en el mismo hilo.
        unsafe { CoUninitialize() };
    }
}

impl Transform {
    /// Prueba los codificadores por hardware hasta dar con uno que acepte los ajustes.
    pub fn open(settings: &EncoderSettings) -> Result<Self, String> {
        let mut last = "no hay ningún codificador H.264 por hardware".to_string();
        let found = {
            let _media = Media::start().map_err(|error| error.message())?;
            hardware_encoders().map_err(|error| error.message())?.len()
        };
        for index in 0..found {
            match Self::configure(index, settings) {
                Ok(transform) => return Ok(transform),
                Err(error) => last = error.message(),
            }
        }
        Err(last)
    }

    fn configure(index: usize, settings: &EncoderSettings) -> WinResult<Self> {
        let media = Media::start()?;
        let activate = hardware_encoders()?
            .into_iter()
            .nth(index)
            .ok_or_else(|| windows::core::Error::from(MF_E_NOT_FOUND))?;
        let name = friendly_name(&activate);
        // SAFETY: `activate` es válido y el tipo pedido es el que documenta la enumeración.
        let raw: IMFTransform = unsafe { activate.ActivateObject() }?;
        // SAFETY: `raw` es válido.
        let attributes = unsafe { raw.GetAttributes() }?;
        // SAFETY: lee un entero de un objeto válido.
        let is_async = unsafe { attributes.GetUINT32(&MF_TRANSFORM_ASYNC) }.unwrap_or(0) != 0;
        let events = if is_async {
            set_u32(&attributes, &MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            Some(raw.cast()?)
        } else {
            None
        };
        // No todos lo admiten aquí; también se pide más abajo.
        let _ = set_u32(&attributes, &MF_LOW_LATENCY, 1);

        let codec: ICodecAPI = raw.cast()?;
        configure_codec(&codec, settings);
        // SAFETY: `raw` y el tipo son válidos, y la llamada no se queda con punteros.
        unsafe { raw.SetOutputType(0, &output_type(settings)?, 0) }?;
        // SAFETY: igual que la anterior.
        unsafe { raw.SetInputType(0, &input_type(settings)?, 0) }?;
        // SAFETY: `raw` ya tiene sus dos tipos.
        let info = unsafe { raw.GetOutputStreamInfo(0) }?;
        for message in [
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        ] {
            // SAFETY: estos mensajes no llevan parámetro.
            unsafe { raw.ProcessMessage(message, 0) }?;
        }
        let own_samples =
            (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
        let mut transform = Self {
            raw,
            events,
            codec,
            activate,
            _media: media,
            name,
            frame_ticks: (TICKS as f64 / f64::from(settings.frames_per_second.max(1.0))) as i64,
            time: 0,
            wanted: 0,
            provides_samples: info.dwFlags & own_samples != 0,
            output_bytes: info
                .cbSize
                .max((settings.width * settings.height * 3 / 2) as u32),
            header: Vec::new(),
        };
        transform.read_header();
        Ok(transform)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Codifica una imagen y espera su resultado. Devuelve si es un cuadro clave.
    pub fn encode(
        &mut self,
        nv12: &[u8],
        keyframe: bool,
        out: &mut Vec<u8>,
    ) -> Result<bool, String> {
        out.clear();
        let time = self.time;
        self.time += self.frame_ticks;
        let sample = self
            .submit(nv12, keyframe, time)
            .map_err(|error| error.message())?;
        // Si devolviera otra imagen, el retraso crecería sin que nadie lo notara.
        // SAFETY: `sample` es válido.
        if unsafe { sample.GetSampleTime() }.is_ok_and(|actual| actual != time) {
            return Err("la GPU devolvió un cuadro que no es el enviado".into());
        }
        append(&sample, out).map_err(|error| error.message())?;
        let kinds = nal_kinds(out);
        if kinds.is_empty() {
            return Err("la GPU devolvió un cuadro vacío".into());
        }
        let is_keyframe = kinds.contains(&NAL_IDR);
        if is_keyframe && !kinds.contains(&NAL_SPS) {
            if self.header.is_empty() {
                self.read_header();
            }
            if self.header.is_empty() {
                return Err("la GPU no entrega los datos para empezar a decodificar".into());
            }
            out.splice(0..0, self.header.iter().copied());
        }
        if is_keyframe {
            declare_bt709(out);
        }
        Ok(is_keyframe)
    }

    fn submit(&mut self, nv12: &[u8], keyframe: bool, time: i64) -> WinResult<IMFSample> {
        while self.events.is_some() && self.wanted == 0 {
            self.next_event()?;
        }
        if keyframe {
            set_codec(&self.codec, &CODECAPI_AVEncVideoForceKeyFrame, 1_u32)?;
        }
        let input = sample_from(nv12, time, self.frame_ticks)?;
        // SAFETY: `input` es válido y Media Foundation cuenta sus propias referencias.
        unsafe { self.raw.ProcessInput(0, &input, 0) }?;
        self.wanted = self.wanted.saturating_sub(1);
        for _ in 0..MAX_EVENTS {
            if self.events.is_some() && !self.next_event()? {
                continue;
            }
            if let Some(sample) = self.output()? {
                return Ok(sample);
            }
        }
        Err(MF_E_TRANSFORM_NEED_MORE_INPUT.into())
    }

    /// Espera un aviso. Devuelve si hay un resultado listo.
    fn next_event(&mut self) -> WinResult<bool> {
        let Some(events) = &self.events else {
            return Ok(true);
        };
        // SAFETY: `events` es válido. Puede esperar sin límite: el plazo lo pone
        // quien usa este hilo.
        let event = unsafe { events.GetEvent(MF_EVENT_FLAG_NONE) }?;
        // SAFETY: `event` es válido.
        unsafe { event.GetStatus() }?.ok()?;
        // SAFETY: `event` es válido.
        let kind = unsafe { event.GetType() }?;
        if kind == METransformNeedInput.0 as u32 {
            self.wanted += 1;
        }
        Ok(kind == METransformHaveOutput.0 as u32)
    }

    fn output(&mut self) -> WinResult<Option<IMFSample>> {
        let own = if self.provides_samples {
            None
        } else {
            Some(empty_sample(self.output_bytes)?)
        };
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(own),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0;
        // SAFETY: `buffers` y `status` viven durante la llamada. La muestra es propia
        // o nula, según lo que pide el codificador.
        let result = unsafe { self.raw.ProcessOutput(0, &mut buffers, &mut status) };
        let [buffer] = buffers;
        let sample = ManuallyDrop::into_inner(buffer.pSample);
        drop(ManuallyDrop::into_inner(buffer.pEvents));
        match result {
            Ok(()) => Ok(sample),
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(None),
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // SAFETY: `raw` es válido.
                let kind = unsafe { self.raw.GetOutputAvailableType(0, 0) }?;
                // SAFETY: `kind` lo acaba de ofrecer el propio codificador.
                unsafe { self.raw.SetOutputType(0, &kind, 0) }?;
                self.read_header();
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Guarda SPS y PPS si el codificador los publica aparte.
    fn read_header(&mut self) {
        // SAFETY: `raw` es válido y ya tiene su tipo de salida.
        let Ok(kind) = (unsafe { self.raw.GetOutputCurrentType(0) }) else {
            return;
        };
        // SAFETY: lee un entero de un objeto válido.
        let size = unsafe { kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) }.unwrap_or(0);
        let mut header = vec![0; size as usize];
        // SAFETY: `header` tiene el tamaño que acaba de indicar el objeto.
        let read = unsafe { kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None) };
        if read.is_ok() && nal_kinds(&header).contains(&NAL_SPS) {
            self.header = header;
        }
    }
}

impl Drop for Transform {
    fn drop(&mut self) {
        // SAFETY: `raw` es válido y este mensaje no lleva parámetro.
        let _ = unsafe { self.raw.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0) };
        // SAFETY: `activate` creó `raw`, que ya no se vuelve a usar.
        let _ = unsafe { self.activate.ShutdownObject() };
    }
}

fn hardware_encoders() -> WinResult<Vec<IMFActivate>> {
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut list: *mut Option<IMFActivate> = ptr::null_mut();
    let mut count = 0;
    // SAFETY: los punteros son de variables locales que viven durante la llamada.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&output),
            &mut list,
            &mut count,
        )
    }?;
    if list.is_null() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for index in 0..count as usize {
        // SAFETY: Windows reservó `count` elementos seguidos en `list`.
        let item = unsafe { list.add(index) };
        // SAFETY: cada elemento es válido y se toma una sola vez, con su referencia.
        found.extend(unsafe { item.read() });
    }
    // SAFETY: la memoria es de Windows y ya no se usa. Los objetos siguen vivos.
    unsafe { CoTaskMemFree(Some(list.cast())) };
    Ok(found)
}

fn friendly_name(activate: &IMFActivate) -> String {
    let (mut text, mut length) = (PWSTR::null(), 0);
    // SAFETY: los punteros son de variables locales. Windows reserva el texto.
    let read = unsafe {
        activate.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut text, &mut length)
    };
    if read.is_err() || text.is_null() {
        return "GPU".into();
    }
    // SAFETY: el texto recibido termina en cero.
    let name = unsafe { text.to_string() }.unwrap_or_else(|_| "GPU".into());
    // SAFETY: la memoria es de Windows y ya se copió.
    unsafe { CoTaskMemFree(Some(text.as_ptr().cast())) };
    name
}

/// Ajustes de baja latencia. Cada controlador admite unos y otros no: lo que importa
/// se comprueba en el resultado, no aquí.
fn configure_codec(codec: &ICodecAPI, settings: &EncoderSettings) {
    let bitrate = settings.bitrate;
    let _ = set_codec(codec, &CODECAPI_AVLowLatencyMode, true);
    let _ = set_codec(codec, &CODECAPI_AVEncMPVDefaultBPictureCount, 0_u32);
    let mode = eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32;
    let _ = set_codec(codec, &CODECAPI_AVEncCommonRateControlMode, mode);
    let _ = set_codec(codec, &CODECAPI_AVEncCommonMeanBitRate, bitrate);
    let _ = set_codec(codec, &CODECAPI_AVEncVideoMinQP, MIN_QP);
    let _ = set_codec(codec, &CODECAPI_AVEncMPVGOPSize, settings.keyframe_interval);
    // Lo más rápido: con esta GPU la diferencia de calidad es menor de 1 dB.
    let _ = set_codec(codec, &CODECAPI_AVEncCommonQualityVsSpeed, 0_u32);
}

fn set_codec(codec: &ICodecAPI, key: &GUID, value: impl Into<VARIANT>) -> WinResult<()> {
    let value = value.into();
    // SAFETY: la clave y el valor viven durante la llamada, que los copia.
    unsafe { codec.SetValue(key, &value) }
}

fn set_u32(attributes: &IMFAttributes, key: &GUID, value: u32) -> WinResult<()> {
    // SAFETY: `attributes` es válido y la clave vive durante la llamada.
    unsafe { attributes.SetUINT32(key, value) }
}

fn set_pair(attributes: &IMFAttributes, key: &GUID, high: u32, low: u32) -> WinResult<()> {
    let value = u64::from(high) << 32 | u64::from(low);
    // SAFETY: `attributes` es válido y la clave vive durante la llamada.
    unsafe { attributes.SetUINT64(key, value) }
}

fn set_guid(attributes: &IMFAttributes, key: &GUID, value: &GUID) -> WinResult<()> {
    // SAFETY: `attributes` es válido, y la clave y el valor viven durante la llamada.
    unsafe { attributes.SetGUID(key, value) }
}

/// Lo que comparten la entrada y la salida: tamaño, frecuencia y color BT.709.
fn video_type(settings: &EncoderSettings, format: &GUID) -> WinResult<IMFMediaType> {
    // SAFETY: crea un objeto nuevo y no recibe punteros.
    let kind = unsafe { MFCreateMediaType() }?;
    set_guid(&kind, &MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    set_guid(&kind, &MF_MT_SUBTYPE, format)?;
    let (width, height) = (settings.width as u32, settings.height as u32);
    set_pair(&kind, &MF_MT_FRAME_SIZE, width, height)?;
    let rate = (settings.frames_per_second.max(1.0) * 1000.0) as u32;
    set_pair(&kind, &MF_MT_FRAME_RATE, rate, 1000)?;
    set_pair(&kind, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
    for (key, value) in [
        (&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0),
        (&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0),
        (&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0),
        (&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
        (&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0),
    ] {
        set_u32(&kind, key, value as u32)?;
    }
    Ok(kind)
}

fn output_type(settings: &EncoderSettings) -> WinResult<IMFMediaType> {
    let kind = video_type(settings, &MFVideoFormat_H264)?;
    set_u32(&kind, &MF_MT_AVG_BITRATE, settings.bitrate)?;
    // Los otros perfiles comprimen más, pero OpenH264 retiene la imagen al decodificarlos.
    set_u32(
        &kind,
        &MF_MT_MPEG2_PROFILE,
        eAVEncH264VProfile_Base.0 as u32,
    )?;
    Ok(kind)
}

fn input_type(settings: &EncoderSettings) -> WinResult<IMFMediaType> {
    let kind = video_type(settings, &MFVideoFormat_NV12)?;
    set_u32(&kind, &MF_MT_DEFAULT_STRIDE, settings.width as u32)?;
    Ok(kind)
}

fn empty_sample(bytes: u32) -> WinResult<IMFSample> {
    // SAFETY: crea un objeto nuevo y no recibe punteros.
    let sample = unsafe { MFCreateSample() }?;
    // SAFETY: igual que la anterior.
    let buffer = unsafe { MFCreateMemoryBuffer(bytes) }?;
    // SAFETY: los dos objetos son válidos.
    unsafe { sample.AddBuffer(&buffer) }?;
    Ok(sample)
}

fn sample_from(data: &[u8], time: i64, duration: i64) -> WinResult<IMFSample> {
    let bytes = data.len() as u32;
    let sample = empty_sample(bytes)?;
    // SAFETY: la muestra es válida y tiene un búfer.
    let buffer = unsafe { sample.GetBufferByIndex(0) }?;
    let mut target = ptr::null_mut();
    // SAFETY: `target` es local. El búfer queda bloqueado hasta `Unlock`.
    unsafe { buffer.Lock(&mut target, None, None) }?;
    // SAFETY: el búfer se creó con el tamaño de `data` y no se solapa con él.
    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), target, data.len()) };
    // SAFETY: compensa `Lock`; `target` no se vuelve a usar.
    unsafe { buffer.Unlock() }?;
    // SAFETY: la longitud es la reservada.
    unsafe { buffer.SetCurrentLength(bytes) }?;
    // SAFETY: la muestra es válida.
    unsafe { sample.SetSampleTime(time) }?;
    // SAFETY: la muestra es válida.
    unsafe { sample.SetSampleDuration(duration) }?;
    Ok(sample)
}

/// Copia al final de `out` lo que lleva la muestra.
fn append(sample: &IMFSample, out: &mut Vec<u8>) -> WinResult<()> {
    // SAFETY: la muestra es válida.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }?;
    let (mut data, mut length) = (ptr::null_mut(), 0);
    // SAFETY: los punteros son locales. El búfer queda bloqueado hasta `Unlock`.
    unsafe { buffer.Lock(&mut data, None, Some(&mut length)) }?;
    if !data.is_null() {
        // SAFETY: Windows garantiza `length` bytes legibles mientras dure el bloqueo.
        out.extend_from_slice(unsafe { slice::from_raw_parts(data, length as usize) });
    }
    // SAFETY: compensa `Lock`; `data` no se vuelve a usar.
    unsafe { buffer.Unlock() }
}

/// Tipos de las unidades NAL de un cuadro en formato Annex B.
fn nal_kinds(data: &[u8]) -> Vec<u8> {
    data.windows(4)
        .filter(|bytes| bytes[..3] == [0, 0, 1])
        .map(|bytes| bytes[3] & 0x1F)
        .collect()
}
