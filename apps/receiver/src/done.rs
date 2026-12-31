use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sharedesktop_protocol::FrameDone;
use sharedesktop_transport::Waker;

/// Un cuadro que la ventana no dibuja en este tiempo se confirma igual. Minimizada
/// no dibuja nunca, y el host dejaría de enviar esperando la confirmación.
const SHOW_LIMIT: Duration = Duration::from_millis(100);
/// Cada confirmación incluye a las anteriores: perder las viejas no importa.
const MAX_READY: usize = 64;

/// Confirmaciones pendientes de enviar. Las anotan el hilo que decodifica y la
/// ventana, y las envía el dueño de la conexión.
#[derive(Debug, Default, Clone)]
pub struct Confirmations(Arc<Mutex<Inner>>);

#[derive(Debug, Default)]
struct Inner {
    ready: VecDeque<FrameDone>,
    /// Cuadro entregado a la ventana que todavía no se dibujó.
    waiting: Option<(u64, Instant)>,
    waker: Option<Waker>,
}

impl Confirmations {
    pub fn set_waker(&self, waker: Waker) {
        self.lock().waker = Some(waker);
    }

    /// El cuadro pasó a la ventana.
    pub fn handed_over(&self, sequence: u64, now: Instant) {
        self.lock().waiting = Some((sequence, now));
    }

    /// Ya no hay nada que hacer con el cuadro, que llegó en `received`.
    pub fn done(&self, sequence: u64, shown: bool, received: Instant) {
        let mut inner = self.lock();
        inner.add(sequence, shown, received);
        if let Some(waker) = &inner.waker {
            waker.wake();
        }
    }

    pub fn take(&self, now: Instant) -> VecDeque<FrameDone> {
        let mut inner = self.lock();
        if let Some((sequence, since)) = inner.waiting
            && now.saturating_duration_since(since) >= SHOW_LIMIT
        {
            inner.add(sequence, false, since);
        }
        std::mem::take(&mut inner.ready)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn add(&mut self, sequence: u64, shown: bool, received: Instant) {
        if self.waiting.is_some_and(|(waiting, _)| waiting <= sequence) {
            self.waiting = None;
        }
        if self.ready.len() == MAX_READY {
            self.ready.pop_front();
        }
        self.ready.push_back(FrameDone {
            sequence,
            shown,
            receiver_us: u64::try_from(received.elapsed().as_micros()).unwrap_or(u64::MAX),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(confirmations: &Confirmations, now: Instant) -> Vec<(u64, bool)> {
        let ready = confirmations.take(now);
        ready.iter().map(|d| (d.sequence, d.shown)).collect()
    }

    #[test]
    fn una_ventana_que_no_dibuja_tambien_confirma() {
        let confirmations = Confirmations::default();
        let start = Instant::now();
        confirmations.handed_over(7, start);
        assert!(taken(&confirmations, start + SHOW_LIMIT / 2).is_empty());
        assert_eq!(taken(&confirmations, start + SHOW_LIMIT), [(7, false)]);
        // Una sola vez.
        assert!(taken(&confirmations, start + SHOW_LIMIT * 2).is_empty());
    }

    #[test]
    fn lo_dibujado_se_confirma_como_mostrado() {
        let confirmations = Confirmations::default();
        let start = Instant::now();
        confirmations.handed_over(1, start);
        confirmations.done(1, true, start);
        confirmations.handed_over(2, start);
        assert_eq!(taken(&confirmations, start), [(1, true)]);
        assert_eq!(taken(&confirmations, start + SHOW_LIMIT), [(2, false)]);
    }

    #[test]
    fn sin_nadie_que_las_envie_no_crecen() {
        let confirmations = Confirmations::default();
        let start = Instant::now();
        for sequence in 0..1000 {
            confirmations.done(sequence, true, start);
        }
        let ready = taken(&confirmations, start);
        assert_eq!(ready.len(), MAX_READY);
        assert_eq!(ready.last(), Some(&(999, true)));
    }
}
