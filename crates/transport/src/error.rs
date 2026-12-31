use std::{fmt, io};

use rustls::AlertDescription;
use sharedesktop_protocol::{MessageKind, ProtocolError};

#[derive(Debug)]
pub enum TransportError {
    /// El otro equipo se fue sin enviar `Bye`.
    Closed,
    Timeout,
    Rejected(String),
    Unexpected(MessageKind),
    Protocol(ProtocolError),
    Io(io::Error),
    /// La conexión cifrada no se pudo establecer o alguien la alteró.
    Tls(rustls::Error),
    /// Uno de los dos quiere emparejar y el otro no.
    PurposeMismatch,
    /// Fallo de este programa, ajeno a la conexión.
    Internal(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => write!(f, "el otro equipo cerró la conexión sin despedirse"),
            Self::Timeout => write!(f, "el otro equipo no respondió a tiempo"),
            // Con {:?} el texto recibido no puede enviar códigos a la terminal.
            Self::Rejected(reason) => write!(f, "el host rechazó la conexión: {reason:?}"),
            Self::Unexpected(kind) => write!(f, "mensaje inesperado: {kind:?}"),
            Self::Protocol(error) => write!(f, "error de protocolo: {error}"),
            Self::Internal(message) => write!(f, "{message}"),
            Self::Io(error) => write!(f, "error de red: {error}"),
            Self::Tls(error) => write!(f, "error de la conexión cifrada: {error}"),
            Self::PurposeMismatch => write!(
                f,
                "un equipo está emparejando y el otro no; para emparejar, usa --emparejar en los dos"
            ),
        }
    }
}

impl std::error::Error for TransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Protocol(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Tls(error) => Some(error),
            _ => None,
        }
    }
}

impl From<ProtocolError> for TransportError {
    fn from(error: ProtocolError) -> Self {
        Self::Protocol(error)
    }
}

impl From<rustls::Error> for TransportError {
    fn from(error: rustls::Error) -> Self {
        use rustls::Error::{AlertReceived, NoApplicationProtocol};
        match error {
            NoApplicationProtocol | AlertReceived(AlertDescription::NoApplicationProtocol) => {
                Self::PurposeMismatch
            }
            error => Self::Tls(error),
        }
    }
}

impl From<io::Error> for TransportError {
    fn from(error: io::Error) -> Self {
        use io::ErrorKind::{
            BrokenPipe, ConnectionAborted, ConnectionReset, NotConnected, TimedOut, UnexpectedEof,
            WouldBlock,
        };
        match error.kind() {
            BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected | UnexpectedEof => {
                Self::Closed
            }
            // Un tiempo agotado es TimedOut en Windows y WouldBlock en Linux.
            TimedOut | WouldBlock => Self::Timeout,
            _ => Self::Io(error),
        }
    }
}
