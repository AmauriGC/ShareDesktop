use std::fmt;

use crate::{MessageKind, PROTOCOL_VERSION};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    UnknownKind(u8),
    /// Mensaje conocido que no corresponde a este lado o a este momento.
    NotAllowed(MessageKind),
    TooLong {
        len: usize,
        max: usize,
    },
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
            Self::NotAllowed(kind) => write!(f, "mensaje no permitido aquí: {kind:?}"),
            Self::TooLong { len, max } => {
                write!(f, "mensaje de {len} bytes; el máximo es {max}")
            }
            Self::Truncated => write!(f, "mensaje incompleto"),
            Self::TrailingBytes(count) => write!(f, "sobran {count} bytes en el mensaje"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "un equipo usa la versión {version} del protocolo y el otro la {PROTOCOL_VERSION}; \
                 actualiza ShareDesktop en el de la versión menor"
            ),
            Self::UnknownCodec(codec) => write!(f, "códec de video desconocido: {codec}"),
            Self::InvalidField(field) => write!(f, "valor no válido en {field}"),
            Self::Malformed => write!(f, "contenido del mensaje no válido"),
        }
    }
}

impl std::error::Error for ProtocolError {}
