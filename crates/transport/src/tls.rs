use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError},
    time::Instant,
};

use rustls::{ClientConnection, Connection, ServerConnection};
use sharedesktop_protocol::{HEADER_LEN, Header, Message, Role, decode, encode};
use sharedesktop_security::{
    Fingerprint, Identity, Purpose, client_config, peer_fingerprint, server_config, server_name,
};

use crate::{
    IO_TIMEOUT, Transport, TransportError,
    tcp::{remaining, write_all},
};

const READ_CHUNK: usize = 32 * 1024;
/// Lo que se lee y descarta al rechazar, para que el motivo llegue.
const MAX_DISCARDED: usize = 64 * 1024;

/// Conexión TLS 1.3 con identidad obligatoria en los dos lados.
///
/// Un hilo lee y otro escribe. `rustls` guarda todo el estado junto, así que se
/// protege con un `Mutex`, pero **nunca se espera a la red con él tomado**: un
/// envío lento no impide leer.
pub struct TlsTransport {
    shared: Arc<Shared>,
    deadline: Option<Instant>,
    send_buf: Vec<u8>,
}

struct Shared {
    role: Role,
    peer: Fingerprint,
    channel: [u8; 32],
    link: Link,
    /// Solo lo usa el hilo que lee. Es común a los clones porque, al terminar el
    /// saludo, puede haber ya datos del siguiente mensaje.
    incoming: Mutex<Incoming>,
}

struct Link {
    stream: TcpStream,
    tls: Mutex<Connection>,
    /// Quien lo tiene es el único que escribe en el socket: los registros TLS
    /// deben salir en el orden en que se cifraron.
    outgoing: Mutex<Vec<u8>>,
}

struct Incoming {
    encrypted: Box<[u8]>,
    /// Ya descifrado y sin entregar, desde `start`.
    plain: Vec<u8>,
    start: usize,
    message: Vec<u8>,
}

impl TlsTransport {
    /// Lado del receptor. `deadline` cubre todo el saludo TLS.
    pub fn connect(
        stream: TcpStream,
        identity: &Identity,
        purpose: Purpose,
        deadline: Instant,
    ) -> Result<Self, TransportError> {
        let config = client_config(identity, purpose)?;
        let role = match purpose {
            Purpose::Session => Role::Receiver,
            Purpose::Pairing => Role::Pairing,
        };
        let connection = ClientConnection::new(config, server_name()?)?;
        Self::handshake(stream, connection.into(), role, purpose, deadline)
    }

    /// Lado del host.
    pub fn accept(
        stream: TcpStream,
        identity: &Identity,
        purpose: Purpose,
        deadline: Instant,
    ) -> Result<Self, TransportError> {
        let config = server_config(identity, purpose)?;
        let role = match purpose {
            Purpose::Session => Role::Host,
            Purpose::Pairing => Role::Pairing,
        };
        let connection = ServerConnection::new(config)?;
        Self::handshake(stream, connection.into(), role, purpose, deadline)
    }

    fn handshake(
        stream: TcpStream,
        connection: Connection,
        role: Role,
        purpose: Purpose,
        deadline: Instant,
    ) -> Result<Self, TransportError> {
        stream.set_nodelay(true)?;
        let link = Link {
            stream,
            tls: Mutex::new(connection),
            outgoing: Mutex::new(Vec::new()),
        };
        let mut incoming = Incoming {
            encrypted: vec![0; READ_CHUNK].into(),
            plain: Vec::new(),
            start: 0,
            message: Vec::new(),
        };
        link.flush(deadline)?;
        while lock(&link.tls).is_handshaking() {
            incoming.fill(&link, deadline)?;
        }
        link.flush(deadline)?;

        let (peer, channel) = {
            let tls = lock(&link.tls);
            // Sin ALPN en común rustls ya falla, pero no si el otro no envía ninguno.
            if tls.alpn_protocol() != Some(purpose.alpn()) {
                return Err(TransportError::PurposeMismatch);
            }
            let peer = peer_fingerprint(&tls).ok_or(rustls::Error::NoCertificatesPresented)?;
            // `tls-exporter`, RFC 9266.
            let channel =
                tls.export_keying_material([0; 32], b"EXPORTER-Channel-Binding", Some(b""))?;
            (peer, channel)
        };
        Ok(Self {
            shared: Arc::new(Shared {
                role,
                peer,
                channel,
                link,
                incoming: Mutex::new(incoming),
            }),
            deadline: Some(deadline),
            send_buf: Vec::new(),
        })
    }

    /// Identidad demostrada del otro equipo. Que sea de confianza lo decide quien
    /// llama, antes de leer ningún mensaje.
    pub fn peer(&self) -> Fingerprint {
        self.shared.peer
    }

    /// Valor único de esta conexión, igual en los dos lados.
    pub fn channel(&self) -> [u8; 32] {
        self.shared.channel
    }

    /// Envía el motivo y cierra. Cerrar con datos sin leer haría que el sistema
    /// descartara el motivo; por eso se lee, sin interpretarlo, lo que falte.
    pub fn reject(mut self, reason: &str) {
        if crate::reject(&mut self, reason).is_err() {
            return;
        }
        let deadline = self.message_deadline();
        let mut stream = &self.shared.link.stream;
        let _ = stream.shutdown(Shutdown::Write);
        let (mut buf, mut discarded) = ([0; 1024], 0);
        while let Ok(left) = remaining(deadline) {
            if stream.set_read_timeout(Some(left)).is_err() {
                return;
            }
            match stream.read(&mut buf) {
                Ok(read) if read > 0 && discarded < MAX_DISCARDED => discarded += read,
                _ => return,
            }
        }
    }

    /// Cambia las claves de cifrado de la sesión, como hace TLS por su cuenta tras
    /// muchos datos. Solo hace falta en las pruebas.
    #[doc(hidden)]
    pub fn refresh_keys(&self) -> Result<(), TransportError> {
        lock(&self.shared.link.tls).refresh_traffic_keys()?;
        self.shared.link.flush(self.message_deadline())
    }

    fn message_deadline(&self) -> Instant {
        let limit = Instant::now() + IO_TIMEOUT;
        self.deadline.map_or(limit, |deadline| deadline.min(limit))
    }
}

impl Transport for TlsTransport {
    fn send(&mut self, message: &Message) -> Result<(), TransportError> {
        encode(message, &mut self.send_buf)?;
        let deadline = self.message_deadline();
        self.shared.link.send(&self.send_buf, deadline)
    }

    fn recv(&mut self) -> Result<Message, TransportError> {
        let deadline = self.message_deadline();
        let shared = &*self.shared;
        let mut incoming = lock(&shared.incoming);
        let mut header = [0; HEADER_LEN];
        incoming.read_exact(&shared.link, &mut header, deadline)?;
        let header = Header::parse(header, shared.role)?;
        let mut message = std::mem::take(&mut incoming.message);
        message.resize(header.len, 0);
        let result = incoming.read_exact(&shared.link, &mut message, deadline);
        let decoded = result.and_then(|()| Ok(decode(header.kind, &message)?));
        incoming.message = message;
        decoded
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    fn try_clone(&self) -> Result<Box<dyn Transport>, TransportError> {
        Ok(Box::new(Self {
            shared: Arc::clone(&self.shared),
            deadline: self.deadline,
            send_buf: Vec::new(),
        }))
    }

    fn close(&self) {
        // Falla solo si ya estaba cerrada.
        let _ = self.shared.link.stream.shutdown(Shutdown::Both);
    }
}

impl Link {
    fn send(&self, mut plain: &[u8], deadline: Instant) -> Result<(), TransportError> {
        {
            let mut outgoing = lock(&self.outgoing);
            while !plain.is_empty() {
                outgoing.clear();
                {
                    let mut tls = lock(&self.tls);
                    let taken = tls.writer().write(plain)?;
                    if taken == 0 {
                        return Err(TransportError::Closed);
                    }
                    plain = &plain[taken..];
                    take_encrypted(&mut tls, &mut outgoing)?;
                }
                write_all(&self.stream, &outgoing, deadline)?;
            }
        }
        // El hilo que lee pudo dejar algo mientras este tenía el turno.
        self.flush(deadline)
    }

    /// Envía lo que TLS genera por su cuenta: el saludo, una alerta o un cambio de
    /// claves. Si otro hilo está escribiendo no espera, porque ese hilo comprueba
    /// al terminar si quedó algo.
    fn flush(&self, deadline: Instant) -> Result<(), TransportError> {
        while lock(&self.tls).wants_write() {
            let mut outgoing = match self.outgoing.try_lock() {
                Ok(outgoing) => outgoing,
                Err(TryLockError::Poisoned(error)) => error.into_inner(),
                Err(TryLockError::WouldBlock) => return Ok(()),
            };
            outgoing.clear();
            take_encrypted(&mut lock(&self.tls), &mut outgoing)?;
            write_all(&self.stream, &outgoing, deadline)?;
        }
        Ok(())
    }
}

impl Incoming {
    fn read_exact(
        &mut self,
        link: &Link,
        mut buf: &mut [u8],
        deadline: Instant,
    ) -> Result<(), TransportError> {
        loop {
            let ready = &self.plain[self.start..];
            let count = ready.len().min(buf.len());
            buf[..count].copy_from_slice(&ready[..count]);
            self.start += count;
            buf = &mut buf[count..];
            if buf.is_empty() {
                return Ok(());
            }
            self.plain.clear();
            self.start = 0;
            self.fill(link, deadline)?;
        }
    }

    /// Lee del socket una vez y descifra lo que haya llegado.
    fn fill(&mut self, link: &Link, deadline: Instant) -> Result<(), TransportError> {
        let mut stream = &link.stream;
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        let read = match stream.read(&mut self.encrypted) {
            Ok(0) => return Err(TransportError::Closed),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let result = self.decrypt(&link.tls, read);
        // También tras un error: así el otro equipo recibe la alerta con el motivo.
        let flushed = link.flush(deadline);
        result.and(flushed)
    }

    fn decrypt(&mut self, tls: &Mutex<Connection>, read: usize) -> Result<(), TransportError> {
        let mut pending = &self.encrypted[..read];
        while !pending.is_empty() {
            let mut tls = lock(tls);
            tls.read_tls(&mut pending)?;
            tls.process_new_packets()?;
            match tls.reader().read_to_end(&mut self.plain) {
                Ok(_) => return Err(TransportError::Closed),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

fn take_encrypted(tls: &mut Connection, buf: &mut Vec<u8>) -> io::Result<()> {
    while tls.wants_write() {
        tls.write_tls(buf)?;
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
