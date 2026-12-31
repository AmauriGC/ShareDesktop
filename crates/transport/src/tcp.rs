use std::{
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use sharedesktop_protocol::{HEADER_LEN, Header, Message, decode, encode};

use crate::{Transport, TransportError};

/// Plazo para enviar o recibir un mensaje completo.
pub const IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct TcpTransport {
    stream: TcpStream,
    deadline: Option<Instant>,
    send_buf: Vec<u8>,
    recv_buf: Vec<u8>,
}

impl TcpTransport {
    pub fn new(stream: TcpStream) -> Result<Self, TransportError> {
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            deadline: None,
            send_buf: Vec::new(),
            recv_buf: Vec::new(),
        })
    }

    pub fn connect(addr: SocketAddr, timeout: Duration) -> Result<Self, TransportError> {
        Self::new(TcpStream::connect_timeout(&addr, timeout)?)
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
        let mut pending = self.send_buf.as_slice();
        while !pending.is_empty() {
            self.stream.set_write_timeout(Some(remaining(deadline)?))?;
            match self.stream.write(pending) {
                Ok(0) => return Err(TransportError::Closed),
                Ok(written) => pending = &pending[written..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn recv(&mut self) -> Result<Message, TransportError> {
        let deadline = self.message_deadline();
        let mut header = [0; HEADER_LEN];
        read_exact(&mut self.stream, &mut header, deadline)?;
        let header = Header::parse(header)?;
        self.recv_buf.resize(header.len, 0);
        read_exact(&mut self.stream, &mut self.recv_buf, deadline)?;
        Ok(decode(header.kind, &self.recv_buf)?)
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    fn try_clone(&self) -> Result<Box<dyn Transport>, TransportError> {
        Ok(Box::new(Self {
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

fn remaining(deadline: Instant) -> Result<Duration, TransportError> {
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
