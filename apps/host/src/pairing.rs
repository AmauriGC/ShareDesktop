use std::{
    net::TcpListener,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

use sharedesktop_security::{Code, Offer, Purpose, Store};
use sharedesktop_transport::{PairingError, TlsTransport, pair_with_receiver};

use crate::{Options, accept::Acceptor};

/// Lo que se tarda como mucho en atender que pidan parar.
const STOP_INTERVAL: Duration = Duration::from_millis(100);

/// Muestra un código nuevo con `show` y espera a que un receptor lo use. Devuelve
/// el nombre del receptor, ya guardado. Mientras tanto no se comparte nada.
pub fn pair(
    listener: &TcpListener,
    store: &Store,
    name: &str,
    options: &Options,
    show: impl FnOnce(&Code),
) -> Result<String, PairingError> {
    let code = Code::generate()?;
    let offer = Offer::new(code.clone(), Instant::now());
    let expires = offer.expires();
    let offer = Arc::new(Mutex::new(offer));
    let running = Arc::new(AtomicUsize::new(0));
    let (sender, results) = channel();
    let _acceptor = {
        let (store, offer, running) = (store.clone(), Arc::clone(&offer), Arc::clone(&running));
        let name = name.to_string();
        Acceptor::start(listener, &options.reporter, move |stream, deadline| {
            running.fetch_add(1, Ordering::SeqCst);
            let result = TlsTransport::accept(stream, store.identity(), Purpose::Pairing, deadline)
                .map_err(PairingError::from)
                .and_then(|transport| pair_with_receiver(transport, &store, &offer, &name));
            running.fetch_sub(1, Ordering::SeqCst);
            let _ = sender.send(result);
        })?
    };
    show(&code);
    drop(code);

    loop {
        if options.controls.is_stopped() {
            return Err(PairingError::Cancelled);
        }
        let left = expires.saturating_duration_since(Instant::now());
        match results.recv_timeout(left.min(STOP_INTERVAL)) {
            Ok(Ok(name)) => return Ok(name),
            Ok(Err(error)) => {
                let (left, spent) = {
                    let offer = offer.lock().unwrap_or_else(PoisonError::into_inner);
                    (offer.attempts_left(), offer.is_spent())
                };
                options
                    .reporter
                    .warn(&format!("Intento fallido: {error}. Quedan {left}"));
                // El último intento puede estar todavía en marcha y acertar.
                if spent && running.load(Ordering::SeqCst) == 0 {
                    return Err(PairingError::Expired);
                }
            }
            Err(RecvTimeoutError::Timeout) if Instant::now() < expires => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(PairingError::Expired);
            }
        }
    }
}
