use std::time::{Duration, Instant};

use sharedesktop_control::Status;

const INTERVAL: Duration = Duration::from_secs(1);

/// Lo enviado desde el último estado.
pub struct Pulse {
    since: Instant,
    frames: u32,
    bytes: u64,
    delays: Vec<u64>,
}

impl Pulse {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            frames: 0,
            bytes: 0,
            delays: Vec::new(),
        }
    }

    pub fn sent(&mut self, bytes: usize) {
        self.frames += 1;
        self.bytes += bytes as u64;
    }

    pub fn confirmed(&mut self, delay_us: u64) {
        self.delays.push(delay_us);
    }

    /// Una vez por segundo, el estado de ese segundo.
    pub fn take(&mut self, now: Instant) -> Option<Status> {
        let elapsed = now.saturating_duration_since(self.since);
        if elapsed < INTERVAL {
            return None;
        }
        let seconds = elapsed.as_secs_f64();
        self.delays.sort_unstable();
        let percentile = |percent: usize| {
            let rank = (self.delays.len() * percent).div_ceil(100);
            let us = self.delays.get(rank.saturating_sub(1))?;
            Some(*us as f64 / 1000.0)
        };
        let status = Status {
            cuadros_por_segundo: f64::from(self.frames) / seconds,
            mbps: self.bytes as f64 * 8.0 / 1_000_000.0 / seconds,
            retraso_ms: percentile(50),
            retraso_p99_ms: percentile(99),
            ..Status::default()
        };
        *self = Self::new(now);
        Some(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_estado_por_segundo() {
        let start = Instant::now();
        let mut pulse = Pulse::new(start);
        for delay in (1..=100).rev() {
            pulse.sent(1_250);
            pulse.confirmed(delay * 1000);
        }
        assert_eq!(pulse.take(start + INTERVAL / 2), None);
        let status = pulse.take(start + INTERVAL * 2).unwrap();
        assert_eq!((status.cuadros_por_segundo, status.mbps), (50.0, 0.5));
        assert_eq!(
            (status.retraso_ms, status.retraso_p99_ms),
            (Some(50.0), Some(99.0))
        );
        // Con la pantalla quieta no se envía nada.
        let quiet = pulse.take(start + INTERVAL * 3).unwrap();
        assert_eq!((quiet.cuadros_por_segundo, quiet.retraso_ms), (0.0, None));
    }
}
