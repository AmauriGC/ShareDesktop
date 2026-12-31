use std::fmt;

use sharedesktop_video::KEYFRAME_INTERVAL;

/// Cuántos cuadros hubo de una clase y cuánto pesaron.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Weight {
    pub count: u64,
    pub bytes: u64,
    pub max: usize,
}

/// Peso de los cuadros según por qué se codificaron así. Un cuadro clave pesa
/// mucho más y por Wi-Fi puede retrasar a los que van detrás.
#[derive(Debug, Default)]
pub struct FrameWeights {
    pub normal: Weight,
    /// El primero, los que pide el receptor y los del paso a negro y la vuelta.
    pub requested: Weight,
    /// Los que el códec inserta cada cierto número de cuadros.
    pub periodic: Weight,
    /// Los que el códec decide por su cuenta porque cambió casi toda la imagen.
    pub scene: Weight,
    requested_next: bool,
    since_keyframe: Option<u32>,
}

impl FrameWeights {
    pub fn request(&mut self) {
        self.requested_next = true;
    }

    pub fn record(&mut self, keyframe: bool, bytes: usize) {
        let since = self.since_keyframe.map(|since| since.saturating_add(1));
        let weight = if !keyframe {
            &mut self.normal
        } else if self.requested_next || since.is_none() {
            &mut self.requested
        } else if since.is_some_and(|since| since >= KEYFRAME_INTERVAL) {
            &mut self.periodic
        } else {
            &mut self.scene
        };
        weight.count += 1;
        weight.bytes += bytes as u64;
        weight.max = weight.max.max(bytes);
        if keyframe {
            self.requested_next = false;
            self.since_keyframe = Some(0);
        } else {
            self.since_keyframe = since;
        }
    }
}

impl fmt::Display for FrameWeights {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, weight) in [
            ("normales", self.normal),
            ("clave, pedidos", self.requested),
            ("clave, periódicos", self.periodic),
            ("clave, por cambio de escena", self.scene),
        ] {
            let kib = |bytes: f64| bytes / 1024.0;
            let mean = weight.bytes as f64 / weight.count.max(1) as f64;
            writeln!(
                f,
                "{name:<28} {:>6} | media {:.1} KiB | máximo {:.1} KiB",
                weight.count,
                kib(mean),
                kib(weight.max as f64)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distingue_por_que_es_clave() {
        let mut weights = FrameWeights::default();
        weights.record(true, 100);
        weights.record(false, 10);
        // Cambio de escena: antes de tiempo y sin que nadie lo pida.
        weights.record(true, 200);
        weights.request();
        weights.record(true, 300);
        for _ in 1..KEYFRAME_INTERVAL {
            weights.record(false, 20);
        }
        weights.record(true, 400);
        let count = |weight: Weight| (weight.count, weight.max);
        assert_eq!(count(weights.requested), (2, 300));
        assert_eq!(count(weights.scene), (1, 200));
        assert_eq!(count(weights.periodic), (1, 400));
        assert_eq!(weights.normal.count, u64::from(KEYFRAME_INTERVAL));
    }
}
