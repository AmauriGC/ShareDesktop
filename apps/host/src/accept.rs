use std::{
    io,
    net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use sharedesktop_control::Reporter;
use sharedesktop_transport::{HANDSHAKE_TIMEOUT, TransportError, is_allowed};

const MAX_PENDING: usize = 8;
const MAX_PENDING_PER_ADDRESS: usize = 2;

/// Acepta conexiones en un hilo y atiende el saludo de cada una en otro, para que
/// un equipo que se conecta y no habla no detenga a los demás.
pub struct Acceptor {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    pending: Arc<Pending>,
    thread: Option<JoinHandle<()>>,
}

impl Acceptor {
    /// `handle` recibe la conexión y el instante en que debe haber terminado. Su
    /// hueco se libera al volver.
    pub fn start(
        listener: &TcpListener,
        reporter: &Reporter,
        handle: impl Fn(TcpStream, Instant) + Send + Sync + 'static,
    ) -> Result<Self, TransportError> {
        let addr = listener.local_addr()?;
        check_address(addr.ip())?;
        let listener = listener.try_clone()?;
        let stop = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(Pending::default());
        let thread = {
            let (stop, pending) = (Arc::clone(&stop), Arc::clone(&pending));
            let reporter = reporter.clone();
            std::thread::Builder::new()
                .name("conexiones".into())
                .spawn(move || {
                    accept_loop(&listener, &reporter, &stop, &pending, &Arc::new(handle))
                })?
        };
        Ok(Self {
            addr,
            stop,
            pending,
            thread: Some(thread),
        })
    }
}

impl Drop for Acceptor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Una conexión propia despierta al hilo, que está esperando otra.
        let woken = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1)).is_ok();
        if let Some(thread) = self.thread.take()
            && woken
        {
            let _ = thread.join();
        }
        self.pending.close_all();
    }
}

/// Rechaza las direcciones públicas y `0.0.0.0`, que serían todas a la vez.
fn check_address(address: IpAddr) -> Result<(), TransportError> {
    if is_allowed(address) {
        return Ok(());
    }
    Err(TransportError::Io(io::Error::new(
        io::ErrorKind::InvalidInput,
        "el host solo puede escuchar en una dirección de este equipo o de la red local",
    )))
}

fn accept_loop<H: Fn(TcpStream, Instant) + Send + Sync + 'static>(
    listener: &TcpListener,
    reporter: &Reporter,
    stop: &AtomicBool,
    pending: &Arc<Pending>,
    handle: &Arc<H>,
) {
    loop {
        let accepted = listener.accept();
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            // El otro equipo se fue antes de ser atendido.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => {
                reporter.warn(&format!("No se pudo aceptar una conexión: {error}"));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        if !is_allowed(peer.ip()) {
            continue;
        }
        let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
        let Ok(slot) = pending.enter(&stream, peer.ip().to_canonical()) else {
            continue;
        };
        let handle = Arc::clone(handle);
        // Si no se puede crear el hilo, la conexión se cierra sola.
        let _ = std::thread::Builder::new()
            .name("saludo".into())
            .spawn(move || {
                let _slot = slot;
                handle(stream, deadline);
            });
    }
}

/// Conexiones que todavía no han demostrado quiénes son.
#[derive(Default)]
struct Pending {
    list: Mutex<(u64, Vec<Entry>)>,
}

struct Entry {
    id: u64,
    address: IpAddr,
    stream: TcpStream,
}

struct Slot {
    id: u64,
    pending: Arc<Pending>,
}

impl Pending {
    /// Ocupa un hueco. Con todos llenos, corta la conexión más antigua: así,
    /// llenarlos de clientes mudos no cierra la puerta a los demás.
    fn enter(self: &Arc<Self>, stream: &TcpStream, address: IpAddr) -> io::Result<Slot> {
        let stream = stream.try_clone()?;
        let mut guard = self.lock();
        let (next_id, entries) = &mut *guard;
        let same_address = |entry: &Entry| entry.address == address;
        let oldest = if entries.iter().filter(|entry| same_address(entry)).count()
            >= MAX_PENDING_PER_ADDRESS
        {
            entries.iter().position(same_address)
        } else {
            (entries.len() >= MAX_PENDING).then_some(0)
        };
        if let Some(index) = oldest {
            let _ = entries.remove(index).stream.shutdown(Shutdown::Both);
        }
        *next_id += 1;
        let id = *next_id;
        entries.push(Entry {
            id,
            address,
            stream,
        });
        Ok(Slot {
            id,
            pending: Arc::clone(self),
        })
    }

    fn close_all(&self) {
        for entry in self.lock().1.drain(..) {
            let _ = entry.stream.shutdown(Shutdown::Both);
        }
    }

    fn lock(&self) -> MutexGuard<'_, (u64, Vec<Entry>)> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.pending.lock().1.retain(|entry| entry.id != self.id);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn is_closed(client: &mut TcpStream) -> bool {
        client
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        matches!(client.read(&mut [0]), Ok(0))
    }

    #[test]
    fn no_se_escucha_en_todas_las_direcciones() {
        for bad in ["0.0.0.0", "::", "8.8.8.8", "100.100.1.1"] {
            assert!(check_address(bad.parse().unwrap()).is_err(), "{bad}");
        }
        for good in ["127.0.0.1", "192.168.0.10"] {
            assert!(check_address(good.parse().unwrap()).is_ok(), "{good}");
        }
    }

    #[test]
    fn al_llenarse_se_corta_la_mas_antigua() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let pending = Arc::new(Pending::default());
        let enter = |address: [u8; 4]| {
            let client = TcpStream::connect(addr).unwrap();
            let slot = pending.enter(&listener.accept().unwrap().0, address.into());
            (client, slot.unwrap())
        };

        // La tercera de una misma dirección corta la primera de esa dirección.
        let mut all = vec![enter([10, 0, 0, 1]), enter([10, 0, 0, 2])];
        all.push(enter([10, 0, 0, 2]));
        all.push(enter([10, 0, 0, 2]));
        let closed: Vec<_> = all.iter_mut().map(|(c, _)| is_closed(c)).collect();
        assert_eq!(closed, [false, true, false, false]);

        // Con el total lleno se corta la más antigua de todas.
        for last in 3..8 {
            all.push(enter([10, 0, 0, last]));
        }
        assert!(!is_closed(&mut all[0].0));
        let mut newest = enter([10, 0, 0, 100]);
        assert!(is_closed(&mut all[0].0));
        assert!(!is_closed(&mut newest.0));
        assert_eq!(pending.lock().1.len(), MAX_PENDING);

        drop((all, newest));
        assert!(pending.lock().1.is_empty());
    }
}
