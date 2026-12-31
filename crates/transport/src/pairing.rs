//! Diálogo de emparejamiento sobre una conexión TLS propia, que después se cierra.
//!
//! El receptor confirma primero: si el host lo hiciera antes, cualquiera podría
//! obtener su confirmación sin conocer el código.

use std::{
    fmt,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use sharedesktop_protocol::Message;
use sharedesktop_security::{
    Code, Confirmation, Exchange, Offer, PairingContext, Permission, SecurityError, Side, Store,
};

use crate::{TlsTransport, Transport, TransportError};

#[derive(Debug)]
pub enum PairingError {
    /// El código no coincide, o alguien está en medio de la conexión.
    WrongCode,
    /// El código caducó, ya se usó o se acabaron los intentos.
    Expired,
    /// Quien controla el programa pidió parar.
    Cancelled,
    Transport(TransportError),
    Security(SecurityError),
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongCode => write!(
                f,
                "el código no coincide. Si estás seguro de haberlo escrito bien, puede haber \
                 alguien interfiriendo en la red"
            ),
            Self::Expired => write!(f, "el código ya no es válido; pide otro en el host"),
            Self::Cancelled => write!(f, "se canceló el emparejamiento"),
            Self::Transport(error) => error.fmt(f),
            Self::Security(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PairingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(error) => Some(error),
            Self::Security(error) => Some(error),
            _ => None,
        }
    }
}

impl From<TransportError> for PairingError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

impl From<SecurityError> for PairingError {
    fn from(error: SecurityError) -> Self {
        Self::Security(error)
    }
}

const WRONG_CODE: &str = "código incorrecto";
const EXPIRED: &str = "código no válido";

/// Lado del receptor. Devuelve el nombre del host, ya guardado en `store`.
pub fn pair_with_host(
    mut transport: TlsTransport,
    store: &Store,
    code: &Code,
    name: &str,
    address: String,
) -> Result<String, PairingError> {
    let context = PairingContext {
        host: transport.peer(),
        receiver: store.identity().fingerprint(),
        channel: transport.channel(),
    };
    let (exchange, key) = Exchange::start(Side::Receiver, code, context);
    transport.send(&Message::PairKey(key))?;
    let confirmation = exchange.finish(&receive_key(&mut transport)?)?;
    transport.send(&Message::PairConfirm(confirmation.ours()))?;
    check(&mut transport, &confirmation)?;

    transport.send(&Message::PairName(name.into()))?;
    let host_name = receive_name(&mut transport)?;
    store.add(
        context.host,
        &host_name,
        Some(address),
        Permission::WeCanView,
    )?;
    Ok(host_name)
}

/// Lado del host. Devuelve el nombre del receptor, ya guardado en `store`.
pub fn pair_with_receiver(
    mut transport: TlsTransport,
    store: &Store,
    offer: &Mutex<Offer>,
    name: &str,
) -> Result<String, PairingError> {
    let offer = || offer.lock().unwrap_or_else(PoisonError::into_inner);
    let context = PairingContext {
        host: store.identity().fingerprint(),
        receiver: transport.peer(),
        channel: transport.channel(),
    };
    let received = receive_key(&mut transport)?;
    // El intento se gasta aquí, antes de responder, y no al comprobar el resultado.
    let Some(code) = offer().begin_attempt(Instant::now()) else {
        transport.reject(EXPIRED);
        return Err(PairingError::Expired);
    };
    let (exchange, key) = Exchange::start(Side::Host, &code, context);
    let confirmation = exchange.finish(&received)?;
    transport.send(&Message::PairKey(key))?;
    match check(&mut transport, &confirmation) {
        Err(PairingError::WrongCode) => {
            transport.reject(WRONG_CODE);
            return Err(PairingError::WrongCode);
        }
        result => result?,
    }
    if !offer().complete(Instant::now()) {
        transport.reject(EXPIRED);
        return Err(PairingError::Expired);
    }
    transport.send(&Message::PairConfirm(confirmation.ours()))?;

    let receiver_name = receive_name(&mut transport)?;
    store.add(
        context.receiver,
        &receiver_name,
        None,
        Permission::CanViewUs,
    )?;
    transport.send(&Message::PairName(name.into()))?;
    // El receptor cierra cuando ya lo leyó.
    let _ = transport.recv();
    Ok(receiver_name)
}

fn receive_key(transport: &mut TlsTransport) -> Result<Vec<u8>, PairingError> {
    match receive(transport)? {
        Message::PairKey(key) => Ok(key),
        other => Err(TransportError::Unexpected(other.kind()).into()),
    }
}

fn receive_name(transport: &mut TlsTransport) -> Result<String, PairingError> {
    match receive(transport)? {
        Message::PairName(name) => Ok(name),
        other => Err(TransportError::Unexpected(other.kind()).into()),
    }
}

fn check(transport: &mut TlsTransport, confirmation: &Confirmation) -> Result<(), PairingError> {
    match receive(transport)? {
        Message::PairConfirm(theirs) if confirmation.verify(&theirs) => Ok(()),
        Message::PairConfirm(_) => Err(PairingError::WrongCode),
        other => Err(TransportError::Unexpected(other.kind()).into()),
    }
}

fn receive(transport: &mut TlsTransport) -> Result<Message, PairingError> {
    match transport.recv()? {
        Message::Reject { reason } => Err(match reason.as_str() {
            WRONG_CODE => PairingError::WrongCode,
            EXPIRED => PairingError::Expired,
            _ => TransportError::Rejected(reason).into(),
        }),
        message => Ok(message),
    }
}
