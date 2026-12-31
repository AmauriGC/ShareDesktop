use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

use sharedesktop_protocol::{HEADER_LEN, Header, Message, Role, decode, encode};

use crate::{Transport, TransportError};

/// Plazo para enviar o recibir un mensaje completo.
pub const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// TCP sin cifrar. Solo para las pruebas del protocolo: los programas usan
/// [`TlsTransport`](crate::TlsTransport).
#[derive(Debug)]
pub struct TcpTransport {
    role: Role,
    stream: TcpStream,
    deadline: Option<Instant>,
    send_buf: Vec<u8>,
    recv_buf: Vec<u8>,
}

impl TcpTransport {
    /// `role` es el de este lado.
    pub fn new(stream: TcpStream, role: Role) -> Result<Self, TransportError> {
        stream.set_nodelay(true)?;
        Ok(Self {
            role,
            stream,
            deadline: None,
            send_buf: Vec::new(),
            recv_buf: Vec::new(),
        })
    }

    fn message_deadline(&self) -> Instant {
        let limit = Instant::now() + IO_TIMEOUT;
        self.deadline.map_or(limit, |deadline| deadline.min(limit))
    }
}

impl Transport for TcpTransport {
    fn send(&mut self, message: &Message) -> Result<(), TransportError> {
        encode(message, &mut self.send_buf)?;
        let deadline = self.message_deadline();
        write_all(&self.stream, &self.send_buf, deadline)
    }

    fn recv(&mut self) -> Result<Message, TransportError> {
        let deadline = self.message_deadline();
        let mut header = [0; HEADER_LEN];
        read_exact(&mut self.stream, &mut header, deadline)?;
        let header = Header::parse(header, self.role)?;
        self.recv_buf.resize(header.len, 0);
        read_exact(&mut self.stream, &mut self.recv_buf, deadline)?;
        Ok(decode(header.kind, &self.recv_buf)?)
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    fn try_clone(&self) -> Result<Box<dyn Transport>, TransportError> {
        Ok(Box::new(Self {
            role: self.role,
            stream: self.stream.try_clone()?,
            deadline: self.deadline,
            send_buf: Vec::new(),
            recv_buf: Vec::new(),
        }))
    }

    fn close(&self) {
        // Falla solo si ya estaba cerrada.
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Escribe todo antes del plazo.
pub fn write_all(
    mut stream: &TcpStream,
    mut pending: &[u8],
    deadline: Instant,
) -> Result<(), TransportError> {
    while !pending.is_empty() {
        stream.set_write_timeout(Some(remaining(deadline)?))?;
        match stream.write(pending) {
            Ok(0) => return Err(TransportError::Closed),
            Ok(written) => pending = &pending[written..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn remaining(deadline: Instant) -> Result<Duration, TransportError> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(TransportError::Timeout);
    }
    Ok(left)
}

/// Como `Read::read_exact`, pero el plazo cubre todo el bloque. Con un plazo por
/// lectura, enviar un byte de vez en cuando mantendría la conexión ocupada.
fn read_exact(
    stream: &mut TcpStream,
    mut buf: &mut [u8],
    deadline: Instant,
) -> Result<(), TransportError> {
    while !buf.is_empty() {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        match stream.read(buf) {
            Ok(0) => return Err(TransportError::Closed),
            Ok(read) => buf = &mut buf[read..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
