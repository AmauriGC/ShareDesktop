//! Transporte de datos entre el host y el receptor.

mod clock;
mod connection;
mod error;
mod handshake;
mod histogram;
mod local;
mod pairing;
mod tcp;
mod tls;

use std::time::Instant;

use sharedesktop_protocol::Message;

pub use clock::now_us;
pub use connection::{Connection, Notice, Waker};
pub use error::TransportError;
pub use handshake::{
    Accepted, HANDSHAKE_TIMEOUT, client_handshake, receive_hello, reject, send_welcome,
};
pub use histogram::Histogram;
pub use local::{
    DEFAULT_PORT, Interface, LocalNetwork, choose_interface, is_allowed, parse_address,
};
pub use pairing::{PairingError, pair_with_host, pair_with_receiver};
pub use tcp::{IO_TIMEOUT, TcpTransport};
pub use tls::TlsTransport;

/// Canal de mensajes entre los dos equipos.
///
/// Después de un error la conexión ya no es utilizable, porque puede haber
/// quedado un mensaje a medias.
pub trait Transport: Send {
    fn send(&mut self, message: &Message) -> Result<(), TransportError>;

    fn recv(&mut self) -> Result<Message, TransportError>;

    /// Instante límite para todas las operaciones siguientes.
    fn set_deadline(&mut self, deadline: Option<Instant>);

    /// Segundo extremo de la misma conexión: uno lee y el otro escribe.
    fn try_clone(&self) -> Result<Box<dyn Transport>, TransportError>;

    /// Cierra la conexión. En Windows no despierta a un hilo que ya esté leyendo o
    /// escribiendo: ese hilo termina cuando se cumple su plazo.
    fn close(&self);
}
