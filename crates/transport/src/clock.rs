use std::time::{SystemTime, UNIX_EPOCH};

/// Reloj del sistema en microsegundos desde 1970.
pub fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX)
        })
}

/// Tiempo transcurrido. Si el reloj retrocedió, cuenta como 0.
pub fn latency_us(sent_us: u64, received_us: u64) -> u64 {
    received_us.saturating_sub(sent_us)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloj_que_retrocede_cuenta_como_cero() {
        assert_eq!(latency_us(100, 350), 250);
        assert_eq!(latency_us(350, 100), 0);
        assert_eq!(latency_us(u64::MAX, 0), 0);
    }
}
