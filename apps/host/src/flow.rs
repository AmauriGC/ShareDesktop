use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use sharedesktop_protocol::FrameDone;

/// Un cuadro que lleva más tiempo sin confirmar indica que la red se atascó.
const MAX_AGE: Duration = Duration::from_millis(150);
/// Cuadros que se recuerdan. Las excepciones al límite no deben hacer crecer la
/// memoria si el receptor no confirma nunca.
const MAX_REMEMBERED: usize = 256;

/// Cuadros enviados que el receptor todavía no confirmó.
pub struct Flow {
    limit: usize,
    pending: VecDeque<InFlight>,
}

struct InFlight {
    sequence: u64,
    captured: Instant,
    encoded: Instant,
}

/// Retraso de un cuadro que llegó a mostrarse.
#[derive(Debug, PartialEq, Eq)]
pub struct Delay {
    /// Desde que se capturó hasta que llegó la confirmación.
    pub total: Duration,
    /// Lo que no es ni del host ni del receptor: enviar, viajar y volver.
    pub network: Duration,
}

impl Flow {
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            pending: VecDeque::new(),
        }
    }

    /// No conviene codificar más hasta que llegue una confirmación.
    pub fn is_full(&self, now: Instant) -> bool {
        self.pending.len() >= self.limit
            || self
                .pending
                .front()
                .is_some_and(|oldest| now.saturating_duration_since(oldest.encoded) >= MAX_AGE)
    }

    pub fn sent(&mut self, sequence: u64, captured: Instant, encoded: Instant) {
        if self.pending.len() == MAX_REMEMBERED {
            self.pending.pop_front();
        }
        self.pending.push_back(InFlight {
            sequence,
            captured,
            encoded,
        });
    }

    /// Cada confirmación, que llegó en `at`, vale también para los cuadros
    /// anteriores. Solo mide el retraso si ese cuadro se mostró.
    pub fn confirm(&mut self, done: FrameDone, at: Instant) -> Option<Delay> {
        let mut delay = None;
        while let Some(frame) = self
            .pending
            .pop_front_if(|frame| frame.sequence <= done.sequence)
        {
            if frame.sequence == done.sequence && done.shown {
                delay = Some(Delay {
                    total: at.saturating_duration_since(frame.captured),
                    network: at
                        .saturating_duration_since(frame.encoded)
                        .saturating_sub(Duration::from_micros(done.receiver_us)),
                });
            }
        }
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(sequence: u64, shown: bool) -> FrameDone {
        FrameDone {
            sequence,
            shown,
            receiver_us: 10_000,
        }
    }

    #[test]
    fn se_llena_por_cantidad_y_se_libera_al_confirmar() {
        let start = Instant::now();
        let mut flow = Flow::new(3);
        for sequence in 0..3 {
            assert!(!flow.is_full(start));
            flow.sent(sequence, start, start);
        }
        assert!(flow.is_full(start));
        // Lo que no se mostró también libera sitio, pero no mide nada.
        assert_eq!(flow.confirm(done(1, false), start), None);
        assert!(!flow.is_full(start));
        assert_eq!(flow.pending.len(), 1);
    }

    #[test]
    fn se_llena_si_el_mas_antiguo_tarda() {
        let start = Instant::now();
        let mut flow = Flow::new(3);
        assert!(!flow.is_full(start + MAX_AGE));
        flow.sent(0, start, start);
        assert!(!flow.is_full(start + MAX_AGE / 2));
        assert!(flow.is_full(start + MAX_AGE));
    }

    #[test]
    fn separa_la_red_del_total() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut flow = Flow::new(3);
        flow.sent(0, start, at(5));
        assert_eq!(
            flow.confirm(done(0, true), at(45)),
            Some(Delay {
                total: Duration::from_millis(45),
                network: Duration::from_millis(30),
            })
        );
        // Repetida o con un tiempo imposible, no rompe nada.
        assert_eq!(flow.confirm(done(0, true), at(50)), None);
        flow.sent(1, at(50), at(50));
        let delay = flow.confirm(
            FrameDone {
                receiver_us: u64::MAX,
                ..done(1, true)
            },
            at(60),
        );
        assert_eq!(delay.unwrap().network, Duration::ZERO);
    }

    #[test]
    fn sin_confirmaciones_no_crece() {
        let start = Instant::now();
        let mut flow = Flow::new(3);
        for sequence in 0..1000 {
            flow.sent(sequence, start, start);
        }
        assert_eq!(flow.pending.len(), MAX_REMEMBERED);
    }
}
