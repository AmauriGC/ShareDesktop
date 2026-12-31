/// Hasta 100 ms, una casilla por microsegundo; hasta 60 s, una por milisegundo.
const FINE_LEN: u64 = 100_000;
const COARSE_LEN: u64 = 59_900;

/// Tiempos en microsegundos. Ocupa lo mismo dure lo que dure la sesión.
#[derive(Debug)]
pub struct Histogram {
    buckets: Vec<u64>,
    count: u64,
    max_us: u64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: vec![0; (FINE_LEN + COARSE_LEN + 1) as usize],
            count: 0,
            max_us: 0,
        }
    }
}

impl Histogram {
    pub fn record(&mut self, us: u64) {
        let index = if us < FINE_LEN {
            us
        } else {
            FINE_LEN + ((us - FINE_LEN) / 1000).min(COARSE_LEN)
        };
        self.buckets[index as usize] += 1;
        self.count += 1;
        self.max_us = self.max_us.max(us);
    }

    pub fn max_us(&self) -> Option<u64> {
        (self.count > 0).then_some(self.max_us)
    }

    pub fn percentile(&self, percent: u64) -> Option<u64> {
        let target = self.count.saturating_mul(percent).div_ceil(100).max(1);
        let mut seen = 0;
        for (index, &count) in self.buckets.iter().enumerate() {
            seen += count;
            if seen >= target {
                let index = index as u64;
                return Some(if index < FINE_LEN {
                    index
                } else if index < FINE_LEN + COARSE_LEN {
                    FINE_LEN + (index - FINE_LEN) * 1000
                } else {
                    // La última casilla agrupa todo lo demás: se da el máximo.
                    self.max_us
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles() {
        let mut histogram = Histogram::default();
        assert_eq!((histogram.percentile(50), histogram.max_us()), (None, None));
        for us in (1..=100).rev() {
            histogram.record(us);
        }
        assert_eq!(histogram.percentile(50), Some(50));
        assert_eq!(histogram.percentile(99), Some(99));
        assert_eq!(histogram.max_us(), Some(100));
    }

    #[test]
    fn tiempos_largos() {
        let mut histogram = Histogram::default();
        histogram.record(2_345_678);
        assert_eq!(histogram.percentile(50), Some(2_345_000));
        histogram.record(u64::MAX);
        assert_eq!(histogram.percentile(99), Some(u64::MAX));
    }
}
