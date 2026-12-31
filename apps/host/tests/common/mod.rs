//! Identidades temporales y conexiones cifradas para las pruebas.

// Cada archivo de pruebas usa solo una parte.
#![allow(dead_code)]

use std::{
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::mpsc::channel,
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::DisplayMode;
use sharedesktop_security::{Permission, Purpose, Store};
use sharedesktop_transport::{Accepted, TlsTransport, Transport, receive_hello, send_welcome};
use sharedesktop_video::{Captured, FrameSource, I420Frame, SourceError, Timing};

pub fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

/// Equipo nuevo, sin emparejar con nadie. Cargo no da carpeta propia a los ejemplos.
pub fn store(test: &str, name: &str) -> Store {
    let dir = option_env!("CARGO_TARGET_TMPDIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("sharedesktop-pruebas")
        .join(test)
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    Store::open(dir).unwrap()
}

/// `receiver` puede ver la pantalla de `host`.
pub fn trust(host: &Store, receiver: &Store, addr: Option<SocketAddr>) {
    let (host_id, receiver_id) = (host.identity(), receiver.identity());
    host.add(
        receiver_id.fingerprint(),
        "receptor",
        None,
        Permission::CanViewUs,
    )
    .unwrap();
    receiver
        .add(
            host_id.fingerprint(),
            "host",
            addr.map(|addr| addr.to_string()),
            Permission::WeCanView,
        )
        .unwrap();
}

/// Un host y un receptor ya emparejados.
pub fn paired(test: &str) -> (Store, Store) {
    let (host, receiver) = (store(test, "host"), store(test, "receptor"));
    trust(&host, &receiver, None);
    (host, receiver)
}

pub fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

pub fn connect(addr: SocketAddr, store: &Store) -> TlsTransport {
    let stream = TcpStream::connect(addr).unwrap();
    TlsTransport::connect(stream, store.identity(), Purpose::Session, deadline()).unwrap()
}

/// Host hecho a mano: acepta y completa el saludo.
pub fn accept(listener: &TcpListener, store: &Store, mode: DisplayMode) -> TlsTransport {
    let stream = listener.accept().unwrap().0;
    let mut server =
        TlsTransport::accept(stream, store.identity(), Purpose::Session, deadline()).unwrap();
    receive_hello(&mut server).unwrap();
    let accepted = Accepted {
        mode,
        is_test_image: false,
    };
    send_welcome(&mut server, accepted).unwrap();
    server.set_deadline(None);
    server
}

/// Red simulada entre el receptor y el host.
#[derive(Debug, Clone, Copy)]
pub struct Network {
    /// Hacia el receptor.
    pub bytes_per_second: f64,
    /// En cada sentido.
    pub latency: Duration,
    /// Cada cuánto deja de pasar todo, y durante cuánto tiempo.
    pub pauses: Option<(Duration, Duration)>,
}

/// Se pone delante de `target` y retrasa los datos como lo haría esa red. Guarda sin
/// límite lo que no da tiempo a entregar, que es el peor caso para el retraso.
pub fn slow_proxy(target: SocketAddr, network: Network) -> SocketAddr {
    let (listener, addr) = listen();
    thread::spawn(move || {
        let client = listener.accept().unwrap().0;
        let server = TcpStream::connect(target).unwrap();
        let start = Instant::now();
        let pump = |from: &TcpStream, to: &TcpStream, bytes_per_second: f64| {
            let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
            to.set_nodelay(true).unwrap();
            let (sender, chunks) = channel::<(Instant, Vec<u8>)>();
            thread::spawn(move || {
                let mut free = Instant::now();
                let mut buf = [0; 4096];
                while let Ok(read @ 1..) = from.read(&mut buf) {
                    let cost = Duration::from_secs_f64(read as f64 / bytes_per_second);
                    free = network.after_pause(start, free.max(Instant::now())) + cost;
                    if sender
                        .send((free + network.latency, buf[..read].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
            });
            thread::spawn(move || {
                for (due, chunk) in chunks {
                    thread::sleep(due.saturating_duration_since(Instant::now()));
                    if to.write_all(&chunk).is_err() {
                        break;
                    }
                }
                let _ = to.shutdown(Shutdown::Write);
            });
        };
        pump(&server, &client, network.bytes_per_second);
        pump(&client, &server, f64::INFINITY);
    });
    addr
}

impl Network {
    /// Cada ciclo termina con la pausa.
    fn after_pause(&self, start: Instant, at: Instant) -> Instant {
        let Some((every, length)) = self.pauses else {
            return at;
        };
        let phase = (at - start).as_secs_f64() % every.as_secs_f64();
        if phase < (every - length).as_secs_f64() {
            return at;
        }
        at + every.saturating_sub(Duration::from_secs_f64(phase))
    }
}

/// Ruido que cambia en cada cuadro. Ocupa mucho, al contrario que el patrón.
pub struct Noise {
    image: I420Frame,
    seed: u32,
    /// Filas con ruido; el resto queda quieto.
    rows: usize,
}

impl Noise {
    pub fn new(width: usize, height: usize, rows: usize) -> Self {
        Self {
            image: I420Frame::new(width, height).unwrap(),
            seed: 1,
            rows,
        }
    }

    /// Llena de detalle la parte quieta. Así un cuadro clave pesa mucho más que los
    /// demás, como pasa con el texto.
    pub fn with_background(mut self) -> Self {
        let width = self.image.width();
        for (position, value) in self.image.planes_mut().y.iter_mut().enumerate() {
            let (x, y) = (position % width, position / width);
            *value = if (x / 3 * 7 + y / 4 * 13) % 11 < 4 && y % 20 < 12 {
                40
            } else {
                230
            };
        }
        self
    }
}

impl FrameSource for Noise {
    fn size(&self) -> (usize, usize) {
        (self.image.width(), self.image.height())
    }

    fn next(&mut self, _tick: u64, _timeout: Duration) -> Result<Captured, SourceError> {
        let captured = Instant::now();
        let len = self.image.width() * self.rows;
        for value in &mut self.image.planes_mut().y[..len] {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            *value = 100 + (self.seed >> 27) as u8;
        }
        Ok(Captured::New(Timing {
            captured,
            capture: captured.elapsed(),
            convert: Duration::ZERO,
            waited: None,
        }))
    }

    fn image(&self) -> Option<&I420Frame> {
        Some(&self.image)
    }

    fn discard(&mut self) {}
}
