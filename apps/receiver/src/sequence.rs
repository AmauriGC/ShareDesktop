/// Detecta cuadros perdidos y decide cuáles sirven.
///
/// Un cuadro H.264 depende de los anteriores: si falta uno, los siguientes no
/// se pueden mostrar bien hasta el próximo cuadro clave.
#[derive(Debug, Default)]
pub struct SequenceTracker {
    next: Option<u64>,
    /// `false` al empezar y después de un salto, hasta el próximo cuadro clave.
    synced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub missing: u64,
    pub usable: bool,
    pub request_keyframe: bool,
}

impl SequenceTracker {
    /// La imagen no se pudo decodificar: hace falta otro cuadro clave.
    pub fn lose_sync(&mut self) {
        self.synced = false;
    }

    pub fn on_frame(&mut self, sequence: u64, keyframe: bool) -> Step {
        let first = self.next.is_none();
        let expected = self.next.unwrap_or(sequence);
        if sequence < expected {
            // Repetido o viejo: no aporta nada.
            return Step {
                missing: 0,
                usable: false,
                request_keyframe: false,
            };
        }
        let missing = sequence - expected;
        self.next = Some(sequence.saturating_add(1));
        if keyframe {
            self.synced = true;
        } else if missing > 0 {
            self.synced = false;
        }
        Step {
            missing,
            usable: self.synced,
            // Una petición por salto, no una por cada cuadro ignorado.
            request_keyframe: !keyframe && (missing > 0 || first),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(missing: u64, usable: bool, request_keyframe: bool) -> Step {
        Step {
            missing,
            usable,
            request_keyframe,
        }
    }

    #[test]
    fn un_salto_pide_un_solo_cuadro_clave() {
        let mut tracker = SequenceTracker::default();
        assert_eq!(tracker.on_frame(0, true), step(0, true, false));
        assert_eq!(tracker.on_frame(1, false), step(0, true, false));
        assert_eq!(tracker.on_frame(4, false), step(2, false, true));
        assert_eq!(tracker.on_frame(5, false), step(0, false, false));
        assert_eq!(tracker.on_frame(6, false), step(0, false, false));
        assert_eq!(tracker.on_frame(7, true), step(0, true, false));
        assert_eq!(tracker.on_frame(8, false), step(0, true, false));
    }

    #[test]
    fn otro_salto_durante_la_espera_vuelve_a_pedir() {
        let mut tracker = SequenceTracker::default();
        tracker.on_frame(0, true);
        assert_eq!(tracker.on_frame(2, false), step(1, false, true));
        assert_eq!(tracker.on_frame(4, false), step(1, false, true));
    }

    #[test]
    fn salto_que_llega_a_un_cuadro_clave_no_pide_otro() {
        let mut tracker = SequenceTracker::default();
        tracker.on_frame(0, true);
        assert_eq!(tracker.on_frame(9, true), step(8, true, false));
    }

    #[test]
    fn un_error_ignora_hasta_el_cuadro_clave() {
        let mut tracker = SequenceTracker::default();
        tracker.on_frame(0, true);
        tracker.lose_sync();
        assert_eq!(tracker.on_frame(1, false), step(0, false, false));
        assert_eq!(tracker.on_frame(2, true), step(0, true, false));
    }

    #[test]
    fn empezar_sin_cuadro_clave_y_cuadros_viejos() {
        let mut tracker = SequenceTracker::default();
        assert_eq!(tracker.on_frame(10, false), step(0, false, true));
        assert_eq!(tracker.on_frame(10, true), step(0, false, false));
        assert_eq!(tracker.on_frame(3, true), step(0, false, false));
        assert_eq!(tracker.on_frame(u64::MAX, true).missing, u64::MAX - 11);
        assert_eq!(tracker.on_frame(u64::MAX, false), step(0, true, false));
    }
}
