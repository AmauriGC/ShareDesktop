//! Transporte de datos entre el host y el receptor.

mod clock;
mod connection;
mod error;
mod handshake;
mod histogram;
mod tcp;

use std::time::Instant;

use sharedesktop_protocol::Message;

pub use clock::{latency_us, now_us};
pub use connection::{Connection, Notice};
pub use error::TransportError;
pub use handshake::{HANDSHAKE_TIMEOUT, client_handshake, server_handshake};
pub use histogram::Histogram;
pub use tcp::{IO_TIMEOUT, TcpTransport};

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

    /// Cierra la conexión y despierta al hilo que esté leyendo.
    fn close(&self);
}
