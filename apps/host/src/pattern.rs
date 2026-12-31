use std::time::{Duration, Instant};

use sharedesktop_video::{
    Captured, FrameSource, I420Frame, SourceError, Timing, VideoError, color::rgb_to_yuv,
};

const BARS: [[u8; 3]; 8] = [
    [255, 255, 255],
    [255, 255, 0],
    [0, 255, 255],
    [0, 255, 0],
    [255, 0, 255],
    [255, 0, 0],
    [0, 0, 255],
    [0, 0, 0],
];
const BLOCK_COLOR: [u8; 3] = [255, 128, 0];
const DIGIT_COLOR: [u8; 3] = [255, 255, 255];
const BACKGROUND: [u8; 3] = [0, 0, 0];

const DIGIT_WIDTH: usize = 5;
const DIGIT_HEIGHT: usize = 7;
/// Cada número es una fila de 5 bits; el más alto queda a la izquierda.
const DIGITS: [[u8; DIGIT_HEIGHT]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
];

/// Patrón de prueba: barras de color, degradado gris, un bloque en movimiento y
/// el número de cuadro.
pub struct Pattern {
    /// Parte fija, que se dibuja una sola vez.
    background: I420Frame,
    frame: I420Frame,
    /// Imágenes dibujadas en esta sesión.
    drawn: u64,
}

impl Pattern {
    pub fn new(width: usize, height: usize) -> Result<Self, VideoError> {
        let mut background = I420Frame::new(width, height)?;
        let ramp_top = height * 3 / 4 / 2 * 2;
        for (index, color) in BARS.into_iter().enumerate() {
            let left = width * index / BARS.len();
            let right = width * (index + 1) / BARS.len();
            fill(&mut background, (left, 0), (right, ramp_top), color);
        }
        let planes = background.planes_mut();
        for row in planes.y.chunks_exact_mut(width).skip(ramp_top) {
            for (x, value) in row.iter_mut().enumerate() {
                *value = 16 + (x * 219 / (width - 1)) as u8;
            }
        }
        for plane in [planes.u, planes.v] {
            plane[ramp_top / 2 * (width / 2)..].fill(128);
        }
        Ok(Self {
            frame: background.clone(),
            background,
            drawn: 0,
        })
    }

    /// `tick` marca la posición del bloque y `number` es el que se escribe. El
    /// bloque sigue al reloj: si se omiten cuadros, salta en lugar de frenarse.
    pub fn draw(&mut self, tick: u64, number: u64) -> &I420Frame {
        self.frame.copy_from(&self.background);
        let (width, height) = (self.frame.width(), self.frame.height());

        let side = height / 6;
        let x = bounce(tick, width / 320 * 2 + 2, width.saturating_sub(side));
        let y = height / 2;
        fill(&mut self.frame, (x, y), (x + side, y + side), BLOCK_COLOR);
        self.draw_number(number);
        &self.frame
    }

    fn draw_number(&mut self, number: u64) {
        let scale = (self.frame.height() / 90).max(1) * 2;
        let text = format!("{number:06}");
        let advance = (DIGIT_WIDTH + 1) * scale;
        let margin = scale;
        fill(
            &mut self.frame,
            (margin, margin),
            (
                margin + text.len() * advance + scale,
                margin + (DIGIT_HEIGHT + 2) * scale,
            ),
            BACKGROUND,
        );
        for (position, digit) in text.bytes().enumerate() {
            let rows = DIGITS[usize::from(digit - b'0')];
            let left = margin + scale + position * advance;
            for (row, bits) in rows.into_iter().enumerate() {
                let top = margin + (row + 1) * scale;
                for column in 0..DIGIT_WIDTH {
                    if bits & (0x10 >> column) != 0 {
                        let x = left + column * scale;
                        fill(
                            &mut self.frame,
                            (x, top),
                            (x + scale, top + scale),
                            DIGIT_COLOR,
                        );
                    }
                }
            }
        }
    }
}

impl FrameSource for Pattern {
    fn size(&self) -> (usize, usize) {
        (self.frame.width(), self.frame.height())
    }

    fn next(&mut self, tick: u64, _timeout: Duration) -> Result<Captured, SourceError> {
        let captured = Instant::now();
        self.draw(tick, self.drawn);
        self.drawn += 1;
        Ok(Captured::New(Timing {
            captured,
            capture: captured.elapsed(),
            convert: Duration::ZERO,
            waited: None,
        }))
    }

    fn image(&self) -> Option<&I420Frame> {
        (self.drawn > 0).then_some(&self.frame)
    }

    fn discard(&mut self) {
        self.drawn = 0;
    }

    fn is_test_image(&self) -> bool {
        true
    }
}

/// Posición que va y vuelve entre 0 y `limit`.
fn bounce(tick: u64, speed: usize, limit: usize) -> usize {
    if limit == 0 {
        return 0;
    }
    let period = 2 * limit as u64;
    let distance = (tick % period * speed as u64 % period) as usize;
    if distance <= limit {
        distance
    } else {
        2 * limit - distance
    }
}

/// Rellena un rectángulo, ajustado a posiciones pares y recortado a la imagen.
fn fill(
    frame: &mut I420Frame,
    (left, top): (usize, usize),
    (right, bottom): (usize, usize),
    color: [u8; 3],
) {
    let (width, height) = (frame.width(), frame.height());
    let [y, u, v] = rgb_to_yuv(color);
    let (left, right) = (left.min(width) / 2, right.min(width) / 2);
    let (top, bottom) = (top.min(height) / 2, bottom.min(height) / 2);
    let planes = frame.planes_mut();
    for row in top * 2..bottom * 2 {
        planes.y[row * width + left * 2..row * width + right * 2].fill(y);
    }
    let half = width / 2;
    for row in top..bottom {
        planes.u[row * half + left..row * half + right].fill(u);
        planes.v[row * half + left..row * half + right].fill(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barras_y_bloque_en_su_sitio() {
        let mut pattern = Pattern::new(1280, 720).unwrap();
        let frame = pattern.draw(0, 0);
        let at = |x: usize, y: usize| {
            let planes = frame.planes();
            let color = y / 2 * 640 + x / 2;
            [planes.y[y * 1280 + x], planes.u[color], planes.v[color]]
        };
        for (index, color) in BARS.into_iter().enumerate() {
            assert_eq!(at(index * 160 + 80, 300), rgb_to_yuv(color));
        }
        assert_eq!(at(10, 370), rgb_to_yuv(BLOCK_COLOR));
        assert_eq!(at(0, 719), [16, 128, 128]);
        assert_eq!(at(1279, 719), [235, 128, 128]);
    }

    #[test]
    fn cambia_con_el_turno_y_con_el_numero() {
        let mut pattern = Pattern::new(320, 180).unwrap();
        let first = pattern.draw(0, 0).clone();
        assert_ne!(&first, pattern.draw(1, 0));
        assert_ne!(&first, pattern.draw(0, 1));
        assert_eq!(&first, pattern.draw(0, 0));
    }

    #[test]
    fn cualquier_tamano_y_turno_sin_salirse() {
        for (width, height) in [(64, 64), (64, 2160), (3840, 64), (3840, 2160), (66, 90)] {
            let mut pattern = Pattern::new(width, height).unwrap();
            for tick in [0, 1, 999, u64::MAX] {
                pattern.draw(tick, tick);
            }
        }
    }
}
