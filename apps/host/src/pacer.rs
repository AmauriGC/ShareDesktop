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

    /// Cambia el ritmo desde ahora, sin olvidar lo que ya se omitió.
    pub fn set_rate(&mut self, now: Instant, refresh_mhz: u32) {
        *self = Self {
            omitted: self.omitted,
            ..Self::new(now, refresh_mhz)
        };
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
        self.settle(now);
        let tick = self.tick;
        self.tick += 1;
        tick
    }

    /// Cuenta ya como omitidos los turnos perdidos hasta ahora.
    pub fn settle(&mut self, now: Instant) {
        self.omitted += self.skip_lost(now);
    }

    /// Salta los turnos completos ya perdidos sin contarlos, y dice cuántos son.
    pub fn skip_lost(&mut self, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.start).as_nanos();
        let current = elapsed * u128::from(self.refresh_mhz) / 1_000_000_000_000;
        let current = u64::try_from(current).unwrap_or(u64::MAX - 1);
        let lost = current.saturating_sub(self.tick);
        self.tick += lost;
        lost
    }

    /// El turno que toca ahora.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Se llama después de esperar una imagen. Si no hubo ninguna durante el turno
    /// siguiente, ese tiempo no cuenta como omitido.
    pub fn resume(&mut self, now: Instant) {
        self.start += now.saturating_duration_since(self.due(self.tick));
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
    fn una_pausa_no_cuenta_como_omision() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pacer = Pacer::new(start, 10_000);
        pacer.advance(start);
        // La imagen llega 30 ms tarde: el ritmo de 100 ms no se mueve.
        pacer.resume(at(30));
        assert_eq!(pacer.until_due(at(30)), Duration::from_millis(70));
        // Pantalla quieta durante 5 s: se envía ya y se sigue a 100 ms.
        pacer.advance(at(100));
        pacer.resume(at(5_100));
        assert_eq!(pacer.until_due(at(5_100)), Duration::ZERO);
        pacer.advance(at(5_100));
        assert_eq!(pacer.until_due(at(5_100)), Duration::from_millis(100));
        assert_eq!(pacer.omitted(), 0);
        // Un retraso propio sí cuenta.
        pacer.advance(at(5_450));
        assert_eq!(pacer.omitted(), 2);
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

    #[test]
    fn lo_perdido_esperando_a_la_red_se_cuenta_aparte() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pacer = Pacer::new(start, 10_000);
        pacer.advance(start);
        // Codificar tardó hasta los 250 ms: se pierde el turno 1.
        pacer.settle(at(250));
        assert_eq!(pacer.omitted(), 1);
        // La red no deja enviar hasta los 520 ms: se pierden el 2, el 3 y el 4.
        assert_eq!(pacer.skip_lost(at(520)), 3);
        assert_eq!(pacer.advance(at(520)), 5);
        assert_eq!(pacer.omitted(), 1);
        // Una espera más corta que un turno no pierde ninguno.
        assert_eq!(pacer.skip_lost(at(590)), 0);
    }
}
