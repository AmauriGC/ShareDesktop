use std::fmt;

use crate::PROTOCOL_VERSION;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    UnknownKind(u8),
    TooLong { len: usize, max: usize },
    Truncated,
    TrailingBytes(usize),
    UnsupportedVersion(u16),
    UnknownCodec(u8),
    InvalidField(&'static str),
    Malformed,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKind(kind) => write!(f, "tipo de mensaje desconocido: {kind}"),
            Self::TooLong { len, max } => {
                write!(f, "mensaje de {len} bytes; el máximo es {max}")
            }
            Self::Truncated => write!(f, "mensaje incompleto"),
            Self::TrailingBytes(count) => write!(f, "sobran {count} bytes en el mensaje"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "versión de protocolo {version} no compatible; se necesita la {PROTOCOL_VERSION}"
            ),
            Self::UnknownCodec(codec) => write!(f, "códec de video desconocido: {codec}"),
            Self::InvalidField(field) => write!(f, "valor no válido en {field}"),
            Self::Malformed => write!(f, "contenido del mensaje no válido"),
        }
    }
}

impl std::error::Error for ProtocolError {}
