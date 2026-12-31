use std::{fmt, str::FromStr};

use serde::{Serialize, Serializer};

/// Color opaco, escrito como `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 3]);

const DARK_TEXT: Color = Color([0x11; 3]);
const LIGHT_TEXT: Color = Color([0xff; 3]);
/// Mínimo para distinguir un control de lo que lo rodea, según WCAG.
const MIN_CONTRAST: f64 = 3.0;

impl FromStr for Color {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let digits = text.strip_prefix('#').ok_or(())?;
        // `from_str_radix` admitiría un signo.
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(());
        }
        let value = u32::from_str_radix(digits, 16).map_err(|_| ())?;
        let [_, r, g, b] = value.to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Luz que da un color, de 0 a 1, según WCAG.
fn luminance(color: Color) -> f64 {
    let [r, g, b] = color.0.map(|channel| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Contraste entre dos colores, de 1 (iguales) a 21 (blanco y negro).
pub fn contrast(a: Color, b: Color) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Color de texto que mejor se lee sobre `background`.
pub fn readable_on(background: Color) -> Color {
    if contrast(background, DARK_TEXT) >= contrast(background, LIGHT_TEXT) {
        DARK_TEXT
    } else {
        LIGHT_TEXT
    }
}

/// Un control de color `a` se ve sobre un panel de color `b`.
pub fn is_distinguishable(a: Color, b: Color) -> bool {
    contrast(a, b) >= MIN_CONTRAST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_y_escribe() {
        assert_eq!("#C23d17".parse(), Ok(Color([0xc2, 0x3d, 0x17])));
        assert_eq!(Color([0, 10, 255]).to_string(), "#000aff");
        for bad in [
            "", "#", "c23d17", "#c23d1", "#c23d177", "#+23d17", "#ñ3d1", "red",
        ] {
            assert_eq!(bad.parse::<Color>(), Err(()), "{bad}");
        }
    }

    #[test]
    fn el_texto_siempre_se_lee() {
        assert!((contrast(DARK_TEXT, DARK_TEXT) - 1.0).abs() < 1e-9);
        assert!((contrast(Color([0; 3]), LIGHT_TEXT) - 21.0).abs() < 1e-9);
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let color = Color([r, g, b]);
                    // Con una de las dos opciones siempre se supera el mínimo de texto grande.
                    assert!(contrast(color, readable_on(color)) > 4.0, "{color}");
                }
            }
        }
    }
}
