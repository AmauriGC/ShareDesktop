use std::{fmt, time::Duration};

use crate::sequence::Step;

/// Datos desde el último informe.
#[derive(Debug, Default)]
pub struct Window {
    counters: Counters,
    latencies_us: Vec<u64>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Counters {
    frames: u64,
    ignored: u64,
    gaps: u64,
    missing: u64,
    bytes: u64,
}

impl Window {
    pub fn record(&mut self, bytes: usize, latency_us: u64, step: &Step) {
        let counters = &mut self.counters;
        counters.frames += 1;
        counters.ignored += u64::from(!step.usable);
        counters.gaps += u64::from(step.missing > 0);
        counters.missing = counters.missing.saturating_add(step.missing);
        counters.bytes += bytes as u64;
        self.latencies_us.push(latency_us);
    }

    pub fn report(mut self, elapsed: Duration) -> String {
        self.latencies_us.sort_unstable();
        let percentile = |percent| {
            let index = rank(self.latencies_us.len() as u64, percent).saturating_sub(1);
            self.latencies_us.get(index as usize).copied()
        };
        format!(
            "cuadros {} | saltos {} | {:.1} Mbps | p50 {} | p99 {}",
            self.counters.frames,
            self.counters.gaps,
            mbps(self.counters.bytes, elapsed),
            Millis(percentile(50)),
            Millis(percentile(99)),
        )
    }
}

/// Histograma de toda la sesión: ocupa lo mismo dure lo que dure.
#[derive(Debug)]
pub struct Total {
    counters: Counters,
    /// Una casilla por microsegundo. La última agrupa todo lo que tarda más.
    histogram: Vec<u64>,
    max_us: u64,
}

const HISTOGRAM_LEN: usize = 100_001;

impl Default for Total {
    fn default() -> Self {
        Self {
            counters: Counters::default(),
            histogram: vec![0; HISTOGRAM_LEN],
            max_us: 0,
        }
    }
}

impl Total {
    pub fn add(&mut self, window: &Window) {
        self.counters.frames += window.counters.frames;
        self.counters.ignored += window.counters.ignored;
        self.counters.gaps += window.counters.gaps;
        self.counters.missing = self
            .counters
            .missing
            .saturating_add(window.counters.missing);
        self.counters.bytes += window.counters.bytes;
        for &latency in &window.latencies_us {
            let index = usize::try_from(latency).unwrap_or(usize::MAX);
            self.histogram[index.min(HISTOGRAM_LEN - 1)] += 1;
            self.max_us = self.max_us.max(latency);
        }
    }

    pub fn summary(&self, elapsed: Duration, reason: String) -> Summary {
        Summary {
            reason,
            elapsed,
            frames: self.counters.frames,
            ignored: self.counters.ignored,
            gaps: self.counters.gaps,
            missing: self.counters.missing,
            mbps: mbps(self.counters.bytes, elapsed),
            p50_us: self.percentile(50),
            p99_us: self.percentile(99),
            max_us: (self.counters.frames > 0).then_some(self.max_us),
        }
    }

    fn percentile(&self, percent: u64) -> Option<u64> {
        let target = rank(self.counters.frames, percent);
        let mut seen = 0;
        for (index, &count) in self.histogram.iter().enumerate() {
            seen += count;
            if count > 0 && seen >= target {
                // La última casilla no tiene un valor exacto: se da el máximo.
                return Some(if index == HISTOGRAM_LEN - 1 {
                    self.max_us
                } else {
                    index as u64
                });
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub reason: String,
    pub elapsed: Duration,
    pub frames: u64,
    /// Recibidos, pero inservibles hasta el siguiente cuadro clave.
    pub ignored: u64,
    pub gaps: u64,
    pub missing: u64,
    pub mbps: f64,
    pub p50_us: Option<u64>,
    pub p99_us: Option<u64>,
    pub max_us: Option<u64>,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "Sesión terminada: {:?} tras {:.1} s",
            self.reason,
            self.elapsed.as_secs_f64()
        )?;
        writeln!(
            f,
            "cuadros {} | ignorados {} | saltos {} (faltan {}) | {:.1} Mbps",
            self.frames, self.ignored, self.gaps, self.missing, self.mbps
        )?;
        write!(
            f,
            "latencia p50 {} | p99 {} | máxima {}",
            Millis(self.p50_us),
            Millis(self.p99_us),
            Millis(self.max_us)
        )
    }
}

struct Millis(Option<u64>);

impl fmt::Display for Millis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(us) => write!(f, "{:.3} ms", us as f64 / 1000.0),
            None => write!(f, "sin datos"),
        }
    }
}

/// Posición, desde 1, del percentil en una lista ordenada.
fn rank(count: u64, percent: u64) -> u64 {
    count.saturating_mul(percent).div_ceil(100)
}

fn mbps(bytes: u64, elapsed: Duration) -> f64 {
    let seconds = elapsed.as_secs_f64();
    if seconds > 0.0 {
        bytes as f64 * 8.0 / 1_000_000.0 / seconds
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Step = Step {
        missing: 0,
        usable: true,
        request_keyframe: false,
    };

    fn window(latencies: impl Iterator<Item = u64>) -> Window {
        let mut window = Window::default();
        for latency in latencies {
            window.record(1_250, latency, &GOOD);
        }
        window
    }

    #[test]
    fn percentiles_y_mbps() {
        let mut total = Total::default();
        total.add(&window((1..=60).rev()));
        total.add(&window(61..=100));
        let summary = total.summary(Duration::from_secs(1), "fin".into());
        assert_eq!(summary.frames, 100);
        assert_eq!((summary.p50_us, summary.p99_us), (Some(50), Some(99)));
        assert_eq!(summary.max_us, Some(100));
        assert!((summary.mbps - 1.0).abs() < 1e-9);

        let report = window((1..=100).rev()).report(Duration::from_secs(1));
        assert_eq!(
            report,
            "cuadros 100 | saltos 0 | 1.0 Mbps | p50 0.050 ms | p99 0.099 ms"
        );
    }

    #[test]
    fn sin_cuadros_y_con_latencias_enormes() {
        assert!(
            Window::default()
                .report(Duration::ZERO)
                .contains("sin datos")
        );
        let mut total = Total::default();
        let empty = total.summary(Duration::ZERO, String::new());
        assert_eq!((empty.p50_us, empty.max_us), (None, None));
        total.add(&window([5, u64::MAX].into_iter()));
        let summary = total.summary(Duration::from_secs(1), String::new());
        assert_eq!((summary.p50_us, summary.p99_us), (Some(5), Some(u64::MAX)));
    }

    #[test]
    fn cuenta_saltos_e_ignorados() {
        let mut lost = Window::default();
        let gap = Step {
            missing: 3,
            usable: false,
            request_keyframe: true,
        };
        lost.record(10, 1, &gap);
        lost.record(10, 1, &GOOD);
        let mut total = Total::default();
        total.add(&lost);
        let summary = total.summary(Duration::from_secs(1), String::new());
        assert_eq!((summary.gaps, summary.missing, summary.ignored), (1, 3, 1));
    }
}
