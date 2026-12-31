use std::{
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use sharedesktop_control::Reporter;
use sharedesktop_protocol::Hello;
use sharedesktop_security::{Fingerprint, Permission, Purpose, Store};
use sharedesktop_transport::{TlsTransport, Transport, TransportError, receive_hello};

use crate::accept::Acceptor;

const NOT_PAIRED: &str = "este equipo no está emparejado con el host; usa --emparejar en los dos";
const BUSY: &str = "el host ya está compartiendo con otro equipo";

/// Receptor autorizado, con su saludo ya leído.
pub struct Visitor {
    pub id: u64,
    pub name: String,
    pub hello: Hello,
    pub transport: TlsTransport,
    /// El mismo equipo abrió otra conexión, que sustituye a esta.
    pub replaced: Arc<AtomicBool>,
}

/// Recibe a los equipos y entrega al hilo de captura solo los autorizados.
pub struct Desk {
    shared: Arc<Shared>,
    _acceptor: Acceptor,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    arrived: Condvar,
}

#[derive(Default)]
struct State {
    next_id: u64,
    active: Option<Active>,
    waiting: Option<Visitor>,
}

/// Sesión en curso o a punto de empezar.
struct Active {
    id: u64,
    peer: Fingerprint,
    transport: Box<dyn Transport>,
    replaced: Arc<AtomicBool>,
}

impl Desk {
    pub fn open(
        listener: &TcpListener,
        store: &Store,
        reporter: &Reporter,
    ) -> Result<Self, TransportError> {
        let shared = Arc::new(Shared::default());
        let acceptor = {
            let (shared, store) = (Arc::clone(&shared), store.clone());
            let warn = reporter.clone();
            Acceptor::start(listener, reporter, move |stream, deadline| {
                if let Err(error) = shared.receive(stream, &store, deadline) {
                    warn.warn(&format!("Conexión rechazada: {error}"));
                }
            })?
        };
        Ok(Self {
            shared,
            _acceptor: acceptor,
        })
    }

    /// Espera al siguiente receptor, como mucho `timeout`.
    pub fn next(&self, timeout: Duration) -> Option<Visitor> {
        let state = self.shared.lock();
        let (mut state, _) = self
            .shared
            .arrived
            .wait_timeout_while(state, timeout, |state| state.waiting.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        state.waiting.take()
    }

    /// Libera el puesto, salvo que ya lo ocupe la sesión que reemplaza a esta.
    pub fn finish(&self, id: u64) {
        let mut state = self.shared.lock();
        if state.active.as_ref().is_some_and(|active| active.id == id) {
            state.active = None;
        }
    }
}

impl Shared {
    fn receive(
        &self,
        stream: TcpStream,
        store: &Store,
        deadline: Instant,
    ) -> Result<(), TransportError> {
        let mut transport =
            TlsTransport::accept(stream, store.identity(), Purpose::Session, deadline)?;
        let peer = transport.peer();
        let known = store
            .find(peer, Permission::CanViewUs)
            .map_err(|error| TransportError::Internal(error.to_string()))?;
        let Some(known) = known else {
            transport.reject(NOT_PAIRED);
            return Err(TransportError::Internal(format!(
                "el equipo {peer} no está emparejado"
            )));
        };
        let hello = receive_hello(&mut transport)?;
        transport.set_deadline(None);
        self.admit(peer, known.name, hello, transport)
    }

    fn admit(
        &self,
        peer: Fingerprint,
        name: String,
        hello: Hello,
        transport: TlsTransport,
    ) -> Result<(), TransportError> {
        let handle = transport.try_clone()?;
        let mut state = self.lock();
        if let Some(active) = &state.active {
            if active.peer != peer {
                drop(state);
                transport.reject(BUSY);
                return Err(TransportError::Internal(format!(
                    "{name:?} quiso conectarse, pero ya hay una sesión"
                )));
            }
            // Perdió la red y vuelve: la sesión anterior ya no le sirve a nadie.
            active.replaced.store(true, Ordering::Relaxed);
            active.transport.close();
        }
        state.next_id += 1;
        let id = state.next_id;
        let replaced = Arc::new(AtomicBool::new(false));
        state.active = Some(Active {
            id,
            peer,
            transport: handle,
            replaced: Arc::clone(&replaced),
        });
        state.waiting = Some(Visitor {
            id,
            name,
            hello,
            transport,
            replaced,
        });
        self.arrived.notify_one();
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
