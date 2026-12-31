use std::time::{Duration, Instant};

use sharedesktop_protocol::{
    Codec, DisplayMode, Hello, Message, PROTOCOL_VERSION, ProtocolError, Welcome,
};

use crate::{Transport, TransportError};

/// Plazo para completar todo el saludo.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Saludo del receptor. Devuelve el modo elegido por el host.
pub fn client_handshake(
    transport: &mut dyn Transport,
    name: String,
    mode: DisplayMode,
) -> Result<DisplayMode, TransportError> {
    transport.set_deadline(Some(Instant::now() + HANDSHAKE_TIMEOUT));
    transport.send(&Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        name,
        mode,
    }))?;
    let welcome = match transport.recv()? {
        Message::Welcome(welcome) => welcome,
        Message::Reject { reason } => return Err(TransportError::Rejected(reason)),
        other => return Err(TransportError::Unexpected(other.kind())),
    };
    transport.set_deadline(None);
    Ok(welcome.mode)
}

/// Saludo del host. `choose` decide el modo a partir de lo que pide el receptor, o
/// da el motivo para rechazarlo.
pub fn server_handshake(
    transport: &mut dyn Transport,
    choose: impl FnOnce(&Hello) -> Result<DisplayMode, String>,
) -> Result<(Hello, DisplayMode), TransportError> {
    transport.set_deadline(Some(Instant::now() + HANDSHAKE_TIMEOUT));
    let hello = match transport.recv() {
        Ok(Message::Hello(hello)) => hello,
        Ok(other) => return Err(TransportError::Unexpected(other.kind())),
        Err(TransportError::Protocol(error @ ProtocolError::UnsupportedVersion(_))) => {
            transport.send(&Message::Reject {
                reason: error.to_string(),
            })?;
            return Err(error.into());
        }
        Err(error) => return Err(error),
    };
    let mode = match choose(&hello) {
        Ok(mode) => mode,
        Err(reason) => {
            transport.send(&Message::Reject {
                reason: reason.clone(),
            })?;
            return Err(TransportError::Internal(reason));
        }
    };
    transport.send(&Message::Welcome(Welcome {
        version: PROTOCOL_VERSION,
        codec: Codec::H264,
        mode,
    }))?;
    transport.set_deadline(None);
    Ok((hello, mode))
}
