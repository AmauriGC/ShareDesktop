use std::time::{Duration, Instant};

/// Marca cuándo toca cada cuadro. Calcula sobre el instante inicial, así que los
/// pequeños retrasos no se acumulan.
pub struct Pacer {
    start: Instant,
    refresh_mhz: u32,
    tick: u64,
    omitted: u64,
}

impl Pacer {
    pub fn new(start: Instant, refresh_mhz: u32) -> Self {
        Self {
            start,
            refresh_mhz: refresh_mhz.max(1),
            tick: 0,
            omitted: 0,
        }
    }

    pub fn omitted(&self) -> u64 {
        self.omitted
    }

    pub fn until_due(&self, now: Instant) -> Duration {
        self.due(self.tick).saturating_duration_since(now)
    }

    /// Pasa al siguiente turno. Los turnos completos ya perdidos se omiten, en
    /// lugar de recuperarlos con una ráfaga de cuadros viejos.
    ///
    /// Devuelve el turno que se atiende.
    pub fn advance(&mut self, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.start).as_nanos();
        let current = elapsed * u128::from(self.refresh_mhz) / 1_000_000_000_000;
        let current = u64::try_from(current).unwrap_or(u64::MAX - 1);
        self.omitted += current.saturating_sub(self.tick);
        let tick = self.tick.max(current);
        self.tick = tick + 1;
        tick
    }

    fn due(&self, tick: u64) -> Instant {
        let nanos = (u128::from(tick) * 1_000_000_000_000).div_ceil(u128::from(self.refresh_mhz));
        self.start + Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_retraso_no_omite_ni_deriva() {
        let start = Instant::now();
        let mut pacer = Pacer::new(start, 59_940);
        for _ in 0..59_940 {
            let now = start + pacer.until_due(start);
            pacer.advance(now);
        }
        assert_eq!(pacer.omitted(), 0);
        assert_eq!(pacer.until_due(start), Duration::from_secs(1000));
    }

    #[test]
    fn un_retraso_omite_los_turnos_perdidos() {
        let start = Instant::now();
        let mut pacer = Pacer::new(start, 10_000);
        pacer.advance(start);
        // El turno 1 era a los 100 ms; a los 450 ms toca el 4.
        let late = start + Duration::from_millis(450);
        assert_eq!(pacer.until_due(late), Duration::ZERO);
        assert_eq!(pacer.advance(late), 4);
        assert_eq!(pacer.omitted(), 3);
        assert_eq!(pacer.until_due(late), Duration::from_millis(50));
    }
}
