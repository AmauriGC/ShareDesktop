use sharedesktop_video::{
    Content, Encoded, Encoder, EncoderSettings, I420Frame, OpenH264Encoder, VideoError,
};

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
    hardware: bool,
    settings: EncoderSettings,
    content: Content,
    diagnostics: bool,
    description: String,
}

impl VideoEncoder {
    pub fn new(
        settings: EncoderSettings,
        content: Content,
        diagnostics: bool,
        codec: Codec,
        hardware: HardwareFactory,
    ) -> Result<Self, VideoError> {
        let mut description = SOFTWARE_NAME.to_string();
        if codec != Codec::Cpu {
            match hardware(&settings) {
                Ok((active, name)) => {
                    return Ok(Self {
                        active,
                        hardware: true,
                        settings,
                        content,
                        diagnostics,
                        description: name,
                    });
                }
                Err(error) => {
                    if codec == Codec::Gpu {
                        eprintln!("No se pudo usar la GPU: {error}. Se usa el procesador");
                    }
                    description = format!("{SOFTWARE_NAME}; la GPU no se pudo usar: {error}");
                }
            }
        }
        Ok(Self {
            active: software(&settings, content, diagnostics)?,
            hardware: false,
            settings,
            content,
            diagnostics,
            description,
        })
    }

    /// Qué codificador se usó, y por qué se cambió si se cambió.
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Codifica una imagen. Si la GPU falla, la misma imagen sale con OpenH264 como
    /// cuadro clave: el receptor no pierde nada. El segundo valor dice si ocurrió eso.
    pub fn encode(
        &mut self,
        frame: &I420Frame,
        out: &mut Vec<u8>,
    ) -> Result<(Encoded, bool), VideoError> {
        match self.active.encode(frame, out) {
            Err(error) if self.hardware => {
                eprintln!("La GPU falló: {error}. Se continúa con el procesador");
                self.active = software(&self.settings, self.content, self.diagnostics)?;
                self.hardware = false;
                self.description
                    .push_str(&format!("; falló y se siguió con {SOFTWARE_NAME}: {error}"));
                Ok((self.active.encode(frame, out)?, true))
            }
            result => Ok((result?, false)),
        }
    }

    pub fn request_keyframe(&mut self) {
        self.active.request_keyframe();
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
    )?;
    if diagnostics {
        encoder = encoder.with_diagnostics()?;
    }
    Ok(Box::new(encoder))
}
