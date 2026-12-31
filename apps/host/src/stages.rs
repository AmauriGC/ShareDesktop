use std::fmt;

use sharedesktop_transport::Histogram;

/// Tiempos del host en cada etapa.
#[derive(Debug, Default)]
pub struct Stages {
    /// Desde que la pantalla cambia hasta que Windows avisa. No es parte del total.
    pub waited: Histogram,
    /// Traer la imagen a la memoria o, con el patrón, dibujarla.
    pub capture: Histogram,
    pub convert: Histogram,
    pub encode: Histogram,
    pub send: Histogram,
    /// Enviar, viajar y volver la confirmación, sin lo que tarda el receptor.
    pub network: Histogram,
    /// Desde que se captura hasta que el receptor confirma que lo mostró. Incluye el
    /// viaje de vuelta, así que el retraso real es algo menor.
    pub total: Histogram,
}

impl fmt::Display for Stages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, times) in [
            ("(previo)", &self.waited),
            ("capturar", &self.capture),
            ("convertir", &self.convert),
            ("codificar", &self.encode),
            ("enviar", &self.send),
            ("red", &self.network),
            ("total", &self.total),
        ] {
            if let (Some(p50), Some(p99), Some(max)) =
                (times.percentile(50), times.percentile(99), times.max_us())
            {
                writeln!(
                    f,
                    "{name:<12} p50 {:.3} ms | p99 {:.3} ms | máximo {:.3} ms",
                    p50 as f64 / 1000.0,
                    p99 as f64 / 1000.0,
                    max as f64 / 1000.0
                )?;
            }
        }
        Ok(())
    }
}
