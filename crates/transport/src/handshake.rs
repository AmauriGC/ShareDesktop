use std::time::{Duration, Instant};

use sharedesktop_protocol::{
    Codec, DisplayMode, Hello, MIN_PROTOCOL_VERSION, Message, PROTOCOL_VERSION, ProtocolError,
    TEST_IMAGE, Welcome,
};

use crate::{Transport, TransportError};

/// Plazo para completar todo el saludo.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Funciones opcionales que tiene este programa. Todavía ninguna: esta lista es
/// lo que permitirá añadirlas sin romper con los equipos sin actualizar.
const CAPABILITIES: &[&str] = &[];

fn capabilities() -> Vec<String> {
    CAPABILITIES.iter().map(ToString::to_string).collect()
}

/// Lo que el host responde al saludo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted {
    pub mode: DisplayMode,
    /// Envía la imagen de prueba, no una pantalla.
    pub is_test_image: bool,
}

/// Saludo del receptor.
pub fn client_handshake(
    transport: &mut dyn Transport,
    name: String,
    mode: DisplayMode,
) -> Result<Accepted, TransportError> {
    transport.set_deadline(Some(Instant::now() + HANDSHAKE_TIMEOUT));
    let sent = transport.send(&Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        min_version: MIN_PROTOCOL_VERSION,
        name,
        mode,
        capabilities: capabilities(),
    }));
    // Aunque el envío falle, el host pudo dejar dicho por qué rechazó la conexión.
    let welcome = match (transport.recv(), sent) {
        (Ok(Message::Welcome(welcome)), Ok(())) => welcome,
        (Ok(Message::Reject { reason }), _) => return Err(TransportError::Rejected(reason)),
        (_, Err(error)) | (Err(error), _) => return Err(error),
        (Ok(other), _) => return Err(TransportError::Unexpected(other.kind())),
    };
    transport.set_deadline(None);
    Ok(Accepted {
        mode: welcome.mode,
        is_test_image: welcome.capabilities.iter().any(|name| name == TEST_IMAGE),
    })
}

/// Primera parte del saludo del host. El plazo lo pone quien llama.
pub fn receive_hello(transport: &mut dyn Transport) -> Result<Hello, TransportError> {
    match transport.recv() {
        Ok(Message::Hello(hello)) => Ok(hello),
        Ok(other) => Err(TransportError::Unexpected(other.kind())),
        Err(TransportError::Protocol(error @ ProtocolError::UnsupportedVersion(_))) => {
            reject(transport, &error.to_string())?;
            Err(error.into())
        }
        Err(error) => Err(error),
    }
}

pub fn send_welcome(
    transport: &mut dyn Transport,
    Accepted {
        mode,
        is_test_image,
    }: Accepted,
) -> Result<(), TransportError> {
    let mut capabilities = capabilities();
    if is_test_image {
        capabilities.push(TEST_IMAGE.into());
    }
    transport.send(&Message::Welcome(Welcome {
        version: PROTOCOL_VERSION,
        min_version: MIN_PROTOCOL_VERSION,
        codec: Codec::H264,
        mode,
        capabilities,
    }))
}

pub fn reject(transport: &mut dyn Transport, reason: &str) -> Result<(), TransportError> {
    transport.send(&Message::Reject {
        reason: reason.into(),
    })
}
