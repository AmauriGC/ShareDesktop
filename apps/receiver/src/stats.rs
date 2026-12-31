use std::{
    collections::VecDeque,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use sharedesktop_control::{StageTime, Status};
use sharedesktop_transport::Histogram;

use crate::sequence::Step;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Decode,
    Convert,
    Draw,
    /// Desde que el cuadro llega completo hasta que se entrega a la ventana o, sin
    /// ventana, hasta que se decodifica. El retraso total lo mide el host, porque
    /// los relojes de dos equipos no coinciden.
    Receiver,
}

const STAGES: [(Stage, &str); 4] = [
    (Stage::Decode, "decodificar"),
    (Stage::Convert, "convertir"),
    (Stage::Draw, "dibujar"),
    (Stage::Receiver, "en receptor"),
];

/// Segundos que se comparan al principio y al final para ver si hay retraso.
const TREND_LEN: usize = 10;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counters {
    pub frames: u64,
    /// Recibidos, pero inservibles hasta el siguiente cuadro clave.
    pub ignored: u64,
    pub gaps: u64,
    pub missing: u64,
    pub decode_errors: u64,
    /// Decodificados, pero reemplazados por otro más nuevo antes de mostrarse.
    pub replaced: u64,
    pub bytes: u64,
}

/// Datos desde el último informe.
#[derive(Debug, Default)]
pub struct Window {
    counters: Counters,
    times: [Vec<u64>; STAGES.len()],
}

impl Window {
    pub fn record_frame(&mut self, bytes: usize, step: &Step) {
        let counters = &mut self.counters;
        counters.frames += 1;
        counters.ignored += u64::from(!step.usable);
        counters.gaps += u64::from(step.missing > 0);
        counters.missing = counters.missing.saturating_add(step.missing);
        counters.bytes += bytes as u64;
    }

    pub fn record_decode_error(&mut self) {
        self.counters.decode_errors += 1;
    }

    pub fn record_replaced(&mut self) {
        self.counters.replaced += 1;
    }

    pub fn record(&mut self, stage: Stage, us: u64) {
        self.times[stage as usize].push(us);
    }

    /// Mediana y percentil 99 del tiempo en el receptor.
    fn delays(&mut self) -> [Option<u64>; 2] {
        let total = &mut self.times[Stage::Receiver as usize];
        total.sort_unstable();
        [50, 99].map(|percent: usize| {
            let rank = (total.len() * percent).div_ceil(100);
            total.get(rank.saturating_sub(1)).copied()
        })
    }

    /// Lo mismo que `report`, para quien controla el programa.
    pub fn status(&mut self, elapsed: Duration, total: &Total) -> Status {
        let [median, high] = self.delays().map(|us| Some(us? as f64 / 1000.0));
        let seconds = elapsed.as_secs_f64().max(f64::EPSILON);
        Status {
            cuadros_por_segundo: self.counters.frames as f64 / seconds,
            mbps: mbps(self.counters.bytes, elapsed),
            retraso_ms: median,
            retraso_p99_ms: high,
            errores: total.counters.gaps + total.counters.decode_errors,
            etapas: total.medians(),
            ..Status::default()
        }
    }

    pub fn report(&mut self, elapsed: Duration) -> String {
        let [median, high] = self.delays();
        format!(
            "cuadros {} | saltos {} | errores {} | {:.1} Mbps | en receptor p50 {} | p99 {}",
            self.counters.frames,
            self.counters.gaps,
            self.counters.decode_errors,
            mbps(self.counters.bytes, elapsed),
            Millis(median),
            Millis(high),
        )
    }

    fn total_median(&self) -> Option<u64> {
        let mut total = self.times[Stage::Receiver as usize].clone();
        total.sort_unstable();
        total.get(total.len() / 2).copied()
    }
}

/// Lo comparten el hilo que decodifica, la ventana y el que informa.
#[derive(Debug, Default, Clone)]
pub struct SharedWindow(Arc<Mutex<Window>>);

impl SharedWindow {
    pub fn lock(&self) -> MutexGuard<'_, Window> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn take(&self) -> Window {
        std::mem::take(&mut *self.lock())
    }
}

/// Datos de toda la sesión.
#[derive(Debug, Default)]
pub struct Total {
    counters: Counters,
    times: [Histogram; STAGES.len()],
    first_medians: Vec<u64>,
    last_medians: VecDeque<u64>,
}

impl Total {
    pub fn add(&mut self, window: &Window) {
        let (total, new) = (&mut self.counters, &window.counters);
        total.frames += new.frames;
        total.ignored += new.ignored;
        total.gaps += new.gaps;
        total.missing = total.missing.saturating_add(new.missing);
        total.decode_errors += new.decode_errors;
        total.replaced += new.replaced;
        total.bytes += new.bytes;
        for (histogram, times) in self.times.iter_mut().zip(&window.times) {
            for &us in times {
                histogram.record(us);
            }
        }
        if let Some(median) = window.total_median() {
            if self.first_medians.len() < TREND_LEN {
                self.first_medians.push(median);
            }
            if self.last_medians.len() == TREND_LEN {
                self.last_medians.pop_front();
            }
            self.last_medians.push_back(median);
        }
    }

    fn medians(&self) -> Vec<StageTime> {
        STAGES
            .iter()
            .zip(&self.times)
            .filter_map(|((_, name), times)| {
                Some(StageTime {
                    nombre: (*name).into(),
                    ms: times.percentile(50)? as f64 / 1000.0,
                })
            })
            .collect()
    }

    pub fn summary(&self, elapsed: Duration, reason: String) -> Summary {
        Summary {
            reason,
            elapsed,
            counters: self.counters,
            mbps: mbps(self.counters.bytes, elapsed),
            stages: self.times.each_ref().map(|times| {
                Some(StageTimes {
                    p50_us: times.percentile(50)?,
                    p99_us: times.percentile(99)?,
                    max_us: times.max_us()?,
                })
            }),
            first_total_us: average(self.first_medians.iter()),
            last_total_us: average(self.last_medians.iter()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageTimes {
    pub p50_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub reason: String,
    pub elapsed: Duration,
    pub counters: Counters,
    pub mbps: f64,
    stages: [Option<StageTimes>; STAGES.len()],
    /// Media de la mediana del total en los primeros y últimos segundos.
    first_total_us: Option<u64>,
    last_total_us: Option<u64>,
}

impl Summary {
    pub fn stage(&self, stage: Stage) -> Option<StageTimes> {
        self.stages[stage as usize]
    }

    /// El total subió más de la mitad y al menos 2 ms: se acumula retraso.
    pub fn is_falling_behind(&self) -> bool {
        match (self.first_total_us, self.last_total_us) {
            (Some(first), Some(last)) => last > first.saturating_add((first / 2).max(2000)),
            _ => false,
        }
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let counters = &self.counters;
        writeln!(
            f,
            "Sesión terminada: {:?} tras {:.1} s",
            self.reason,
            self.elapsed.as_secs_f64()
        )?;
        writeln!(
            f,
            "cuadros {} | ignorados {} | saltos {} (faltan {}) | errores {} | reemplazados {} | {:.1} Mbps",
            counters.frames,
            counters.ignored,
            counters.gaps,
            counters.missing,
            counters.decode_errors,
            counters.replaced,
            self.mbps
        )?;
        for (stage, name) in STAGES {
            if let Some(times) = self.stage(stage) {
                writeln!(
                    f,
                    "{name:<12} p50 {} | p99 {} | máximo {}",
                    Millis(Some(times.p50_us)),
                    Millis(Some(times.p99_us)),
                    Millis(Some(times.max_us))
                )?;
            }
        }
        write!(
            f,
            "en receptor al principio {} | al final {} | {}",
            Millis(self.first_total_us),
            Millis(self.last_total_us),
            if self.is_falling_behind() {
                "SE ACUMULA RETRASO"
            } else {
                "estable"
            }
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

fn average<'a>(values: impl ExactSizeIterator<Item = &'a u64>) -> Option<u64> {
    let count = values.len() as u128;
    let sum: u128 = values.map(|&value| u128::from(value)).sum();
    u64::try_from(sum.checked_div(count)?).ok()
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
    const SECOND: Duration = Duration::from_secs(1);

    fn window(totals: impl Iterator<Item = u64>) -> Window {
        let mut window = Window::default();
        for us in totals {
            window.record_frame(1_250, &GOOD);
            window.record(Stage::Receiver, us);
        }
        window
    }

    #[test]
    fn percentiles_y_mbps() {
        let mut total = Total::default();
        total.add(&window((1..=60).rev()));
        total.add(&window(61..=100));
        let summary = total.summary(SECOND, "fin".into());
        assert_eq!(summary.counters.frames, 100);
        assert_eq!(
            summary.stage(Stage::Receiver),
            Some(StageTimes {
                p50_us: 50,
                p99_us: 99,
                max_us: 100
            })
        );
        assert_eq!(summary.stage(Stage::Draw), None);
        assert!((summary.mbps - 1.0).abs() < 1e-9);
        assert_eq!(
            window((1..=100).rev()).report(SECOND),
            "cuadros 100 | saltos 0 | errores 0 | 1.0 Mbps | en receptor p50 0.050 ms | p99 0.099 ms"
        );
    }

    #[test]
    fn estado_para_quien_controla() {
        let mut second = window((1..=100).map(|ms| ms * 1000));
        let mut total = Total::default();
        total.add(&second);
        let status = second.status(SECOND, &total);
        assert_eq!((status.cuadros_por_segundo, status.mbps), (100.0, 1.0));
        assert_eq!(
            (status.retraso_ms, status.retraso_p99_ms),
            (Some(50.0), Some(99.0))
        );
        assert_eq!(status.etapas.len(), 1);
        let quiet = Window::default().status(Duration::ZERO, &total);
        assert_eq!((quiet.cuadros_por_segundo, quiet.retraso_ms), (0.0, None));
    }

    #[test]
    fn sin_cuadros() {
        assert!(
            Window::default()
                .report(Duration::ZERO)
                .contains("sin datos")
        );
        let summary = Total::default().summary(Duration::ZERO, String::new());
        assert_eq!(summary.stage(Stage::Receiver), None);
        assert!(!summary.is_falling_behind());
    }

    #[test]
    fn cuenta_saltos_e_ignorados() {
        let mut lost = Window::default();
        let gap = Step {
            missing: 3,
            usable: false,
            request_keyframe: true,
        };
        lost.record_frame(10, &gap);
        lost.record_frame(10, &GOOD);
        let mut total = Total::default();
        total.add(&lost);
        let counters = total.summary(SECOND, String::new()).counters;
        assert_eq!(
            (counters.gaps, counters.missing, counters.ignored),
            (1, 3, 1)
        );
    }

    #[test]
    fn detecta_retraso_que_crece() {
        let behind = |step: u64| {
            let mut total = Total::default();
            for second in 0..30 {
                total.add(&window([8_000 + second * step].into_iter()));
            }
            total.summary(SECOND, String::new()).is_falling_behind()
        };
        assert!(!behind(0));
        assert!(!behind(50));
        assert!(behind(1_000));
    }
}
