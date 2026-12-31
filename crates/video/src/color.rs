//! Conversión de color BT.709 de rango limitado, la única que usa el proyecto.
//!
//! Los conversores de `openh264` aplican BT.601 y alterarían los colores.

use crate::I420Frame;

/// Coeficientes de YUV a RGB en coma fija de 16 bits.
const LUMA: i32 = 76_309; // 1,164383
const V_TO_R: i32 = 117_489; // 1,792741
const U_TO_G: i32 = -13_975; // -0,213249
const V_TO_G: i32 = -34_925; // -0,532909
const U_TO_B: i32 = 138_438; // 2,112402
const HALF: i32 = 1 << 15;

/// Coeficientes de RGB a YUV en coma fija de 16 bits, en el orden B, G, R.
const TO_Y: [i32; 3] = [4_064, 40_254, 11_966];
const TO_U: [i32; 3] = [28_785, -22_189, -6_596];
const TO_V: [i32; 3] = [-2_640, -26_145, 28_785];

/// Imagen de 32 bits por píxel en orden B, G, R y un cuarto byte que se ignora.
/// Las filas pueden llevar relleno.
#[derive(Debug, Clone, Copy)]
pub struct BgraView<'a> {
    data: &'a [u8],
    stride: usize,
    width: usize,
    height: usize,
}

impl<'a> BgraView<'a> {
    /// `None` si `data` no cubre las medidas indicadas.
    pub fn new(data: &'a [u8], stride: usize, width: usize, height: usize) -> Option<Self> {
        let row = width.checked_mul(4)?;
        let needed = match height {
            0 => 0,
            _ => stride.checked_mul(height - 1)?.checked_add(row)?,
        };
        (stride >= row && data.len() >= needed).then_some(Self {
            data,
            stride,
            width,
            height,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Parte de una fila, en bytes. `None` si se sale de la imagen.
    pub fn row(&self, y: usize, left: usize, width: usize) -> Option<&'a [u8]> {
        if y >= self.height || left.checked_add(width)? > self.width {
            return None;
        }
        self.data
            .get(y * self.stride + left * 4..)?
            .get(..width * 4)
    }
}

/// Convierte `source` y la escribe en `out` a partir de `(left, top)`.
///
/// La posición se ajusta a valores pares hacia abajo. Lo que no cabe se recorta,
/// y también el píxel sobrante si un lado de `source` es impar.
pub fn bgra_to_i420(source: &BgraView<'_>, out: &mut I420Frame, (left, top): (usize, usize)) {
    let (left, top) = (left / 2 * 2, top / 2 * 2);
    let out_width = out.width();
    let width = source.width.min(out_width.saturating_sub(left)) / 2 * 2;
    let height = source.height.min(out.height().saturating_sub(top)) / 2 * 2;
    if width == 0 {
        return;
    }
    let half = out_width / 2;
    let planes = out.planes_mut();
    for line in (0..height).step_by(2) {
        let (Some(first), Some(second)) =
            (source.row(line, 0, width), source.row(line + 1, 0, width))
        else {
            return;
        };
        let start = (top + line) * out_width + left;
        row_to_luma(first, &mut planes.y[start..start + width]);
        let start = start + out_width;
        row_to_luma(second, &mut planes.y[start..start + width]);
        let start = (top + line) / 2 * half + left / 2;
        let end = start + width / 2;
        rows_to_chroma(
            first,
            second,
            &mut planes.u[start..end],
            &mut planes.v[start..end],
        );
    }
}

fn row_to_luma(row: &[u8], out: &mut [u8]) {
    for (pixel, out) in row.as_chunks::<4>().0.iter().zip(out) {
        let [b, g, r, _] = pixel.map(i32::from);
        let [to_b, to_g, to_r] = TO_Y;
        *out = ((b * to_b + g * to_g + r * to_r + (16 << 16) + HALF) >> 16) as u8;
    }
}

/// El color de cada bloque de 2x2 es la media de sus cuatro píxeles.
fn rows_to_chroma(first: &[u8], second: &[u8], u: &mut [u8], v: &mut [u8]) {
    let blocks = first
        .as_chunks::<8>()
        .0
        .iter()
        .zip(second.as_chunks::<8>().0);
    for ((a, c), (u, v)) in blocks.zip(u.iter_mut().zip(v)) {
        let sum = |channel: usize| {
            i32::from(a[channel])
                + i32::from(a[channel + 4])
                + i32::from(c[channel])
                + i32::from(c[channel + 4])
        };
        let (b, g, r) = (sum(0), sum(1), sum(2));
        let convert = |[to_b, to_g, to_r]: [i32; 3]| {
            ((b * to_b + g * to_g + r * to_r + (128 << 18) + (1 << 17)) >> 18) as u8
        };
        *u = convert(TO_U);
        *v = convert(TO_V);
    }
}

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

    /// Imagen con un color distinto por píxel y relleno al final de cada fila.
    fn noise(width: usize, height: usize, stride: usize) -> Vec<u8> {
        let mut data = vec![0xEE; stride * height];
        for (y, row) in data.chunks_exact_mut(stride).enumerate() {
            for x in 0..width {
                let seed = x * 31 + y * 57;
                row[x * 4..x * 4 + 3].copy_from_slice(&[
                    seed as u8,
                    (seed * 3) as u8,
                    (seed * 7) as u8,
                ]);
            }
        }
        data
    }

    #[test]
    fn captura_con_los_mismos_colores_que_el_patron() {
        let mut frame = I420Frame::new(64, 64).unwrap();
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let data = [b, g, r, 0].repeat(64 * 64);
                    let view = BgraView::new(&data, 256, 64, 64).unwrap();
                    bgra_to_i420(&view, &mut frame, (0, 0));
                    let planes = frame.planes();
                    let expected = rgb_to_yuv([r, g, b]);
                    for (plane, expected) in [planes.y, planes.u, planes.v].iter().zip(expected) {
                        assert!(plane.iter().all(|value| value.abs_diff(expected) <= 1));
                    }
                }
            }
        }
    }

    #[test]
    fn relleno_y_lados_impares() {
        let (width, height) = (67, 65);
        let tight = noise(width, height, width * 4);
        let padded = noise(width, height, width * 4 + 52);
        let mut a = I420Frame::new(66, 64).unwrap();
        let mut b = a.clone();
        let view = BgraView::new(&tight, width * 4, width, height).unwrap();
        bgra_to_i420(&view, &mut a, (0, 0));
        let view = BgraView::new(&padded, width * 4 + 52, width, height).unwrap();
        bgra_to_i420(&view, &mut b, (0, 0));
        assert_eq!(a, b);
        assert_ne!(a, I420Frame::new(66, 64).unwrap());
    }

    #[test]
    fn vista_que_no_cabe_en_los_datos() {
        let data = [0; 64];
        assert!(BgraView::new(&data, 16, 4, 4).is_some());
        assert!(BgraView::new(&data, 16, 4, 5).is_none());
        assert!(BgraView::new(&data, 12, 4, 4).is_none());
        assert!(BgraView::new(&data, usize::MAX, 4, 4).is_none());
        let view = BgraView::new(&data, 16, 4, 4).unwrap();
        assert!(view.row(4, 0, 1).is_none());
        assert!(view.row(0, 3, 2).is_none());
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
