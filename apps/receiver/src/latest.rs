use std::sync::{Mutex, MutexGuard, PoisonError};

use std::time::Instant;

use sharedesktop_video::I420Frame;

#[derive(Debug, Default)]
pub struct Image {
    pub frame: I420Frame,
    pub sequence: u64,
    /// Cuándo llegó completo.
    pub received: Option<Instant>,
}

/// Pasa la imagen decodificada más reciente a la ventana. Si la ventana va
/// atrasada, la nueva reemplaza a la anterior: nunca se forma una cola.
#[derive(Debug, Default)]
pub struct Latest {
    slot: Mutex<Slot>,
}

#[derive(Debug, Default)]
struct Slot {
    ready: Option<Image>,
    /// Búfer libre para la siguiente imagen.
    spare: Option<Image>,
}

impl Latest {
    /// Entrega una imagen. Devuelve un búfer para la siguiente y si reemplazó a
    /// otra que no llegó a mostrarse.
    pub fn publish(&self, image: Image) -> (Image, bool) {
        let mut slot = self.lock();
        match slot.ready.replace(image) {
            Some(unseen) => (unseen, true),
            None => (slot.spare.take().unwrap_or_default(), false),
        }
    }

    pub fn take(&self) -> Option<Image> {
        self.lock().ready.take()
    }

    /// Devuelve un búfer que ya no se usa.
    pub fn recycle(&self, image: Image) {
        self.lock().spare = Some(image);
    }

    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(sequence: u64) -> Image {
        Image {
            frame: I420Frame::new(64, 64).unwrap(),
            sequence,
            received: None,
        }
    }

    #[test]
    fn solo_queda_la_ultima_y_se_reciclan_los_buferes() {
        let latest = Latest::default();
        assert!(latest.take().is_none());

        assert!(!latest.publish(image(1)).1);
        let (unseen, replaced) = latest.publish(image(2));
        assert!(replaced);
        assert_eq!(unseen.sequence, 1);

        let shown = latest.take().unwrap();
        assert_eq!(shown.sequence, 2);
        assert!(latest.take().is_none());
        latest.recycle(shown);
        let (spare, replaced) = latest.publish(image(3));
        assert!(!replaced);
        assert_eq!(spare.frame.width(), 64);
    }
}
