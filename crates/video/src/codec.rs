use crate::{I420Frame, VideoError};

/// Resultado de codificar una imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoded {
    Frame {
        keyframe: bool,
    },
    /// El codificador omitió la imagen: no hay nada que enviar.
    Skipped,
}

pub trait Encoder: Send {
    /// Codifica una imagen en `out`, que se vacía antes. No retiene cuadros: lo
    /// que devuelve corresponde siempre a `frame`.
    fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError>;

    /// El siguiente cuadro codificado será un cuadro clave.
    fn request_keyframe(&mut self);
}

pub trait Decoder: Send {
    /// Decodifica un cuadro completo en `out`. Devuelve `false` si no produjo
    /// imagen. Después de un error hay que crear otro decodificador.
    fn decode(&mut self, data: &[u8], out: &mut I420Frame) -> Result<bool, VideoError>;
}
