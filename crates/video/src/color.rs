//! Conversión de color BT.709 de rango limitado, la única que usa el proyecto.
//!
//! Los conversores de `openh264` aplican BT.601 y alterarían los colores.

/// Coeficientes de YUV a RGB en coma fija de 16 bits.
const LUMA: i32 = 76_309; // 1,164383
const V_TO_R: i32 = 117_489; // 1,792741
const U_TO_G: i32 = -13_975; // -0,213249
const V_TO_G: i32 = -34_925; // -0,532909
const U_TO_B: i32 = 138_438; // 2,112402
const HALF: i32 = 1 << 15;

/// Convierte un color RGB a `[y, u, v]`.
pub fn rgb_to_yuv([r, g, b]: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = [r, g, b].map(|channel| f32::from(channel) / 255.0);
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let y = 16.0 + 219.0 * luma;
    let u = 128.0 + 224.0 * (b - luma) / 1.8556;
    let v = 128.0 + 224.0 * (r - luma) / 1.5748;
    // `as` satura en los extremos.
    [y, u, v].map(|value| value.round() as u8)
}

/// Convierte una fila a píxeles `0x00RRGGBB`. Cada muestra de color cubre dos píxeles.
pub fn row_to_rgb(y: &[u8], u: &[u8], v: &[u8], out: &mut [u32]) {
    let color = u.iter().zip(v);
    for ((y, (&u, &v)), out) in y
        .as_chunks::<2>()
        .0
        .iter()
        .zip(color)
        .zip(out.as_chunks_mut::<2>().0)
    {
        let u = i32::from(u) - 128;
        let v = i32::from(v) - 128;
        let r = V_TO_R * v + HALF;
        let g = U_TO_G * u + V_TO_G * v + HALF;
        let b = U_TO_B * u + HALF;
        for (out, &y) in out.iter_mut().zip(y) {
            let y = LUMA * (i32::from(y) - 16);
            let channel = |offset: i32| ((y + offset) >> 16).clamp(0, 255) as u32;
            *out = channel(r) << 16 | channel(g) << 8 | channel(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_conocidos_de_bt709() {
        assert_eq!(rgb_to_yuv([0, 0, 0]), [16, 128, 128]);
        assert_eq!(rgb_to_yuv([255, 255, 255]), [235, 128, 128]);
        assert_eq!(rgb_to_yuv([255, 0, 0]), [63, 102, 240]);
        assert_eq!(rgb_to_yuv([0, 255, 0]), [173, 42, 26]);
        assert_eq!(rgb_to_yuv([0, 0, 255]), [32, 240, 118]);
    }

    #[test]
    fn colores_de_ida_y_vuelta() {
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let [y, u, v] = rgb_to_yuv([r, g, b]);
                    let mut out = [0; 2];
                    row_to_rgb(&[y, y], &[u], &[v], &mut out);
                    let [_, r2, g2, b2] = out[0].to_be_bytes();
                    for (before, after) in [(r, r2), (g, g2), (b, b2)] {
                        assert!(
                            before.abs_diff(after) <= 3,
                            "{:?} -> {:?}",
                            [r, g, b],
                            [r2, g2, b2]
                        );
                    }
                    assert_eq!(out[0], out[1]);
                }
            }
        }
    }
}
