use sharedesktop_control::{Event, Reporter};
use sharedesktop_video::{
    Content, Encoded, Encoder, EncoderSettings, I420Frame, OpenH264Encoder, VideoError,
};

use crate::Options;

/// Con qué se codifica el video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Codec {
    /// La GPU si funciona y, si no, el procesador.
    Auto,
    /// Igual que `Auto`, pero avisa como error si la GPU no se puede usar.
    Gpu,
    #[default]
    Cpu,
}

/// Codificador por hardware recién creado, con el nombre que se muestra.
pub type Hardware = (Box<dyn Encoder>, String);
pub type HardwareFactory = fn(&EncoderSettings) -> Result<Hardware, VideoError>;

const SOFTWARE_NAME: &str = "OpenH264 (procesador)";

/// Codifica con la GPU mientras funcione y sigue con OpenH264 si falla.
pub struct VideoEncoder {
    active: Box<dyn Encoder>,
    /// La GPU en uso. Si falla, no se vuelve a intentar hasta la próxima sesión.
    hardware: Option<HardwareFactory>,
    settings: EncoderSettings,
    content: Content,
    diagnostics: bool,
    description: String,
    reporter: Reporter,
}

impl VideoEncoder {
    pub fn new(settings: EncoderSettings, options: &Options) -> Result<Self, VideoError> {
        let (content, diagnostics) = (options.content, options.diagnostics);
        let reporter = options.reporter.clone();
        let mut reason = None;
        let mut on_gpu = None;
        if options.codec != Codec::Cpu {
            match (options.hardware)(&settings) {
                Ok(created) => on_gpu = Some(created),
                Err(error) => {
                    if options.codec == Codec::Gpu {
                        reporter.warn(&format!(
                            "No se pudo usar la GPU: {error}. Se usa el procesador"
                        ));
                    }
                    reason = Some(format!("la GPU no se pudo usar: {error}"));
                }
            }
        }
        let hardware = on_gpu.is_some().then_some(options.hardware);
        let (active, name) = match on_gpu {
            Some(created) => created,
            None => (
                software(&settings, content, diagnostics)?,
                SOFTWARE_NAME.into(),
            ),
        };
        let description = match &reason {
            Some(reason) => format!("{name}; {reason}"),
            None => name.clone(),
        };
        reporter.console(&format!("Codificador: {description}"));
        reporter.event(Event::Encoder {
            nombre: name,
            gpu: hardware.is_some(),
            motivo: reason,
        });
        Ok(Self {
            active,
            hardware,
            settings,
            content,
            diagnostics,
            description,
            reporter,
        })
    }

    /// Qué codificador se usó, y por qué se cambió si se cambió.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Sigue con otros ajustes. El próximo cuadro es clave. Si no se puede, continúa
    /// como estaba.
    pub fn change(&mut self, settings: EncoderSettings) -> Result<(), VideoError> {
        match self.hardware.map(|create| create(&settings)) {
            Some(Ok((active, _))) => {
                self.active = active;
                self.settings = settings;
                Ok(())
            }
            Some(Err(error)) => self.fall_back(settings, &error),
            None => {
                self.active = software(&settings, self.content, self.diagnostics)?;
                self.settings = settings;
                Ok(())
            }
        }
    }

    /// Codifica una imagen. Si la GPU falla, la misma imagen sale con OpenH264 como
    /// cuadro clave: el receptor no pierde nada. El segundo valor dice si ocurrió eso.
    pub fn encode(
        &mut self,
        frame: &I420Frame,
        out: &mut Vec<u8>,
    ) -> Result<(Encoded, bool), VideoError> {
        match self.active.encode(frame, out) {
            Err(error) if self.hardware.is_some() => {
                self.fall_back(self.settings, &error)?;
                Ok((self.active.encode(frame, out)?, true))
            }
            result => Ok((result?, false)),
        }
    }

    pub fn request_keyframe(&mut self) {
        self.active.request_keyframe();
    }

    fn fall_back(
        &mut self,
        settings: EncoderSettings,
        error: &VideoError,
    ) -> Result<(), VideoError> {
        self.active = software(&settings, self.content, self.diagnostics)?;
        self.settings = settings;
        self.hardware = None;
        self.description
            .push_str(&format!("; falló y se siguió con {SOFTWARE_NAME}: {error}"));
        self.reporter.warn(&format!(
            "La GPU falló: {error}. Se continúa con el procesador"
        ));
        self.reporter.event(Event::Encoder {
            nombre: SOFTWARE_NAME.into(),
            gpu: false,
            motivo: Some(format!("la GPU falló: {error}")),
        });
        Ok(())
    }
}

fn software(
    settings: &EncoderSettings,
    content: Content,
    diagnostics: bool,
) -> Result<Box<dyn Encoder>, VideoError> {
    let mut encoder = OpenH264Encoder::new(
        settings.width,
        settings.height,
        settings.frames_per_second,
        content,
    )?
    .with_bitrate(settings.bitrate)?;
    if diagnostics {
        encoder = encoder.with_diagnostics()?;
    }
    Ok(Box::new(encoder))
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        sync::atomic::{AtomicBool, Ordering},
    };

    use sharedesktop_video::KEYFRAME_INTERVAL;

    use super::*;

    thread_local! {
        /// Con qué ajustes se pidió la GPU falsa en esta prueba.
        static CREATED: RefCell<Vec<EncoderSettings>> = const { RefCell::new(Vec::new()) };
    }

    /// Codifica solo si la prueba lo permite.
    struct Fake(OpenH264Encoder, &'static AtomicBool);

    static BROKEN: AtomicBool = AtomicBool::new(true);
    static HEALTHY: AtomicBool = AtomicBool::new(false);

    impl Encoder for Fake {
        fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
            if self.1.load(Ordering::Relaxed) {
                return Err(VideoError::Codec("falsa GPU averiada".into()));
            }
            self.0.encode(frame, out)
        }

        fn request_keyframe(&mut self) {
            self.0.request_keyframe();
        }
    }

    fn fake(settings: &EncoderSettings, broken: &'static AtomicBool) -> Hardware {
        CREATED.with_borrow_mut(|created| created.push(*settings));
        let encoder =
            OpenH264Encoder::new(settings.width, settings.height, 60.0, Content::Camera).unwrap();
        (Box::new(Fake(encoder, broken)), "GPU falsa".into())
    }

    fn options(hardware: HardwareFactory) -> Options {
        Options {
            codec: Codec::Auto,
            hardware,
            reporter: Reporter::Silent,
            ..Options::default()
        }
    }

    fn settings(mbps: u32) -> EncoderSettings {
        EncoderSettings {
            width: 640,
            height: 360,
            frames_per_second: 60.0,
            bitrate: mbps * 1_000_000,
            keyframe_interval: KEYFRAME_INTERVAL,
        }
    }

    /// Lo que pesa un segundo de ruido suave, que gasta todo lo que se le permita.
    fn weight(encoder: &mut VideoEncoder) -> usize {
        let (mut seed, mut data) = (1_u32, Vec::new());
        let mut noise = I420Frame::new(640, 360).unwrap();
        (0..60)
            .map(|_| {
                for value in noise.planes_mut().y {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *value = 16 + (seed >> 28) as u8;
                }
                encoder.encode(&noise, &mut data).unwrap();
                data.len()
            })
            .sum()
    }

    #[test]
    fn si_la_gpu_falla_se_conservan_los_mbps() {
        let after_failing = |mbps| {
            let options = options(|settings| Ok(fake(settings, &BROKEN)));
            let mut encoder = VideoEncoder::new(settings(mbps), &options).unwrap();
            let total = weight(&mut encoder);
            assert!(encoder.description().contains("falló"));
            total
        };
        let (low, high) = (after_failing(1), after_failing(8));
        assert!(low * 3 < high * 2, "{low} y {high}");
    }

    #[test]
    fn una_gpu_que_fallo_no_se_vuelve_a_intentar() {
        let options = options(|settings| Ok(fake(settings, &BROKEN)));
        let mut encoder = VideoEncoder::new(settings(8), &options).unwrap();
        weight(&mut encoder);
        for mbps in [5, 1] {
            encoder.change(settings(mbps)).unwrap();
            let mut data = Vec::new();
            let image = I420Frame::new(640, 360).unwrap();
            let (encoded, replaced) = encoder.encode(&image, &mut data).unwrap();
            assert_eq!(encoded, Encoded::Frame { keyframe: true });
            assert!(!replaced);
        }
        assert_eq!(CREATED.with_borrow(Vec::len), 1);
    }

    #[test]
    fn una_gpu_que_no_arranca_tampoco() {
        fn never(settings: &EncoderSettings) -> Result<Hardware, VideoError> {
            CREATED.with_borrow_mut(|created| created.push(*settings));
            Err(VideoError::Codec("no hay GPU".into()))
        }
        let mut encoder = VideoEncoder::new(settings(8), &options(never)).unwrap();
        encoder.change(settings(5)).unwrap();
        assert_eq!(CREATED.with_borrow(Vec::len), 1);
    }

    #[test]
    fn una_gpu_sana_recibe_los_cambios() {
        let options = options(|settings| Ok(fake(settings, &HEALTHY)));
        let mut encoder = VideoEncoder::new(settings(8), &options).unwrap();
        weight(&mut encoder);
        encoder.change(settings(5)).unwrap();
        weight(&mut encoder);
        assert_eq!(encoder.description(), "GPU falsa");
        CREATED.with_borrow(|created| assert_eq!(*created, [settings(8), settings(5)]));
    }
}
