use sharedesktop_control::{NotApplied, QualityChange};
use sharedesktop_settings::{HZ_OPTIONS, MBPS_RANGE};

use crate::Options;

/// Anota en `options` lo que se puede cambiar y devuelve lo que no, con su motivo.
pub fn apply(options: &mut Options, change: QualityChange) -> Vec<NotApplied> {
    let mut rejected = Vec::new();
    let mut reject = |option: &str, reason: String| {
        rejected.push(NotApplied {
            opcion: option.into(),
            motivo: reason,
        });
    };
    match change.mbps {
        Some(mbps) if is_valid_mbps(mbps) => options.mbps = Some(mbps),
        Some(_) => reject("mbps", mbps_help()),
        None => {}
    }
    match change.hz {
        Some(hz) if is_valid_hz(hz) => options.hz = Some(hz),
        Some(_) => reject("hz", hz_help()),
        None => {}
    }
    if change.resolucion.is_some() {
        reject(
            "resolucion",
            "todavía no se puede cambiar mientras se comparte".into(),
        );
    }
    rejected
}

pub fn is_valid_mbps(mbps: u32) -> bool {
    MBPS_RANGE.contains(&mbps)
}

pub fn is_valid_hz(hz: u32) -> bool {
    HZ_OPTIONS.contains(&hz)
}

pub fn mbps_help() -> String {
    format!(
        "los Mbps van de {} a {}",
        MBPS_RANGE.start(),
        MBPS_RANGE.end()
    )
}

pub fn hz_help() -> String {
    format!(
        "la frecuencia puede ser {}",
        HZ_OPTIONS.map(|hz| hz.to_string()).join(" o ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aplica_lo_valido_y_explica_el_resto() {
        let mut options = Options::default();
        let change = QualityChange {
            mbps: Some(30),
            hz: Some(120),
            resolucion: Some("1280x720".into()),
        };
        let rejected = apply(&mut options, change);
        assert_eq!((options.mbps, options.hz), (Some(30), None));
        let names: Vec<_> = rejected.iter().map(|item| &*item.opcion).collect();
        assert_eq!(names, ["hz", "resolucion"]);
        let absurd = QualityChange {
            mbps: Some(4_000_000),
            ..QualityChange::default()
        };
        assert_eq!(apply(&mut options, absurd).len(), 1);
        assert_eq!(options.mbps, Some(30));
    }
}
