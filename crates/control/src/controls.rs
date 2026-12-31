use std::{
    io::{BufRead, Read},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use crate::{Command, MAX_LINE_BYTES, PairingCode, QualityChange, Reporter, message::decode};

/// Lo que se espera a que el programa termine por las buenas. Una pantalla compartida
/// no puede quedar abierta sin nadie que la controle.
const EXIT_LIMIT: Duration = Duration::from_secs(3);

/// Órdenes recibidas y todavía sin atender.
#[derive(Debug, Clone, Default)]
pub struct Controls(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    stop: AtomicBool,
    pending: Mutex<Pending>,
    arrived: Condvar,
}

#[derive(Debug, Default)]
struct Pending {
    quality: Option<QualityChange>,
    code: Option<PairingCode>,
}

impl Controls {
    /// Atiende las órdenes de la entrada estándar en otro hilo. Si se cierra o piden
    /// parar, el programa termina en pocos segundos aunque algo no responda.
    pub fn from_stdin(reporter: &Reporter) -> std::io::Result<Self> {
        let controls = Self::default();
        let (shared, reporter) = (controls.clone(), reporter.clone());
        thread::Builder::new()
            .name("control".into())
            .spawn(move || {
                shared.attend(&mut std::io::stdin().lock(), &reporter);
                thread::sleep(EXIT_LIMIT);
                std::process::exit(1);
            })?;
        Ok(controls)
    }

    /// Lee hasta que piden parar o se acaba la entrada.
    fn attend(&self, input: &mut dyn BufRead, reporter: &Reporter) {
        let mut line = Vec::new();
        loop {
            line.clear();
            let limit = MAX_LINE_BYTES as u64;
            let read = Read::take(&mut *input, limit).read_until(b'\n', &mut line);
            // Una línea sin terminar es que quien controla murió a mitad.
            if !matches!(read, Ok(1..)) || line.last() != Some(&b'\n') {
                break;
            }
            let text = String::from_utf8_lossy(&line);
            if text.trim().is_empty() {
                continue;
            }
            match decode(text.trim()) {
                Ok(Command::Stop) => break,
                Ok(Command::Quality(change)) => self.request_quality(change),
                Ok(Command::Code { codigo }) => {
                    self.lock().code = Some(codigo);
                    self.0.arrived.notify_all();
                }
                Err(error) => reporter.warn(&error),
            }
        }
        self.stop();
    }

    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::SeqCst);
        // Con el candado, quien iba a esperar el código no se pierde el aviso.
        drop(self.lock());
        self.0.arrived.notify_all();
    }

    pub fn is_stopped(&self) -> bool {
        self.0.stop.load(Ordering::SeqCst)
    }

    /// Varios cambios seguidos se juntan: cuenta lo último de cada opción.
    pub fn request_quality(&self, change: QualityChange) {
        let mut pending = self.lock();
        let old = pending.quality.take().unwrap_or_default();
        pending.quality = Some(QualityChange {
            mbps: change.mbps.or(old.mbps),
            hz: change.hz.or(old.hz),
            resolucion: change.resolucion.or(old.resolucion),
        });
    }

    pub fn take_quality(&self) -> Option<QualityChange> {
        self.lock().quality.take()
    }

    /// Espera el código que escriba el usuario. `None` si piden parar.
    pub fn wait_code(&self) -> Option<PairingCode> {
        let mut pending = self.lock();
        loop {
            if self.is_stopped() {
                return None;
            }
            if let Some(code) = pending.code.take() {
                return Some(code);
            }
            pending = self
                .0
                .arrived
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.0
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attend(input: &[u8]) -> Controls {
        let controls = Controls::default();
        controls.attend(&mut &*input, &Reporter::Silent);
        assert!(controls.is_stopped());
        controls
    }

    #[test]
    fn junta_los_cambios_y_sigue_tras_una_linea_mala() {
        let controls = attend(
            b"{\"v\":1,\"orden\":\"calidad\",\"mbps\":40,\"hz\":30}\nbasura\n\n\xff\n\
              {\"v\":1,\"orden\":\"calidad\",\"mbps\":10}\n{\"v\":1,\"orden\":\"parar\"}\n\
              {\"v\":1,\"orden\":\"calidad\",\"mbps\":50}\n",
        );
        let expected = QualityChange {
            mbps: Some(10),
            hz: Some(30),
            resolucion: None,
        };
        assert_eq!(controls.take_quality(), Some(expected));
        assert_eq!(controls.take_quality(), None);
    }

    #[test]
    fn sin_quien_controle_se_para() {
        attend(b"");
        // Una orden a medias no se obedece.
        let cut = attend(b"{\"v\":1,\"orden\":\"calidad\",\"mbps\":40}");
        assert_eq!(cut.take_quality(), None);
        // Una línea sin fin no llena la memoria.
        attend(&vec![b'x'; MAX_LINE_BYTES * 3]);
    }

    #[test]
    fn esperar_el_codigo_termina_al_parar() {
        let controls = Controls::default();
        let waiting = {
            let controls = controls.clone();
            thread::spawn(move || (controls.wait_code(), controls.wait_code()))
        };
        controls.attend(
            &mut &b"{\"v\":1,\"orden\":\"codigo\",\"codigo\":\"123456\"}\n"[..],
            &Reporter::Silent,
        );
        // Al pararse a la vez, el código puede llegar o no, pero nunca se queda esperando.
        let (_, second) = waiting.join().unwrap();
        assert_eq!(second, None);
    }
}
