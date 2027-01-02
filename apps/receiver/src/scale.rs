use sharedesktop_video::{I420Frame, color::row_to_rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// Rectángulo más grande que cabe centrado y conserva la proporción. Si solo sobra un píxel
/// no se amplía: pasa con las pantallas de lados impares, que el video no admite.
pub fn fit(image: (usize, usize), window: (usize, usize)) -> Rect {
    let (image_width, image_height) = image;
    let (window_width, window_height) = window;
    if image_width == 0 || image_height == 0 {
        return Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
    }
    let is_odd_pixel = |image: usize, window: usize| (image..=image + 1).contains(&window);
    let (width, height) =
        if is_odd_pixel(image_width, window_width) && is_odd_pixel(image_height, window_height) {
            image
        } else if window_width * image_height <= window_height * image_width {
            (window_width, window_width * image_height / image_width)
        } else {
            (window_height * image_width / image_height, window_height)
        };
    Rect {
        x: (window_width - width) / 2,
        y: (window_height - height) / 2,
        width,
        height,
    }
}

/// Precisión de los pesos. La suma de los de un punto es exactamente `ONE`.
const WEIGHT_BITS: u32 = 14;
const ONE: u32 = 1 << WEIGHT_BITS;
/// Bits que se conservan entre los dos pasos, para no redondear dos veces.
const EXTRA_BITS: u32 = 6;

/// Convierte la imagen a los colores de la ventana y la ajusta a su tamaño. Al reducir
/// promedia todo lo que cae en cada píxel, y al ampliar mezcla los vecinos: el texto se
/// ve suave en lugar de dentado. Al mismo tamaño no toca ningún píxel.
#[derive(Debug, Default)]
pub struct Scaler {
    /// Medidas de la imagen y del área para las que valen los pesos.
    sizes: Option<((usize, usize), (usize, usize))>,
    luma: PlaneScaler,
    blue: PlaneScaler,
    red: PlaneScaler,
    pixels: Vec<u32>,
}

impl Scaler {
    /// Dibuja la imagen centrada, con bordes negros, en píxeles `0x00RRGGBB`.
    pub fn render(&mut self, frame: &I420Frame, out: &mut [u32], window: (usize, usize)) {
        let (window_width, window_height) = window;
        if window_width == 0 || out.len() < window_width * window_height {
            return;
        }
        let (width, height) = (frame.width(), frame.height());
        let rect = fit((width, height), window);
        if rect.width == 0 || rect.height == 0 {
            out.fill(0);
            return;
        }
        let same_size = (rect.width, rect.height) == (width, height);
        if !same_size {
            self.prepare((width, height), (rect.width, rect.height));
        }

        let bottom = rect.y + rect.height;
        out[..rect.y * window_width].fill(0);
        out[bottom * window_width..].fill(0);

        let planes = frame.planes();
        let half = width / 2;
        for line in 0..rect.height {
            let start = (rect.y + line) * window_width;
            let target = &mut out[start..start + window_width];
            target[..rect.x].fill(0);
            target[rect.x + rect.width..].fill(0);
            let target = &mut target[rect.x..rect.x + rect.width];
            if same_size {
                let y = &planes.y[line * width..][..width];
                let u = &planes.u[line / 2 * half..][..half];
                let v = &planes.v[line / 2 * half..][..half];
                row_to_rgb(y, u, v, target);
                continue;
            }
            // Dos filas comparten las muestras de color, igual que en el video.
            if line % 2 == 0 {
                self.blue.row(planes.u, line / 2);
                self.red.row(planes.v, line / 2);
            }
            self.luma.row(planes.y, line);
            // Con un ancho impar sobra un píxel, que no se copia.
            row_to_rgb(
                &self.luma.out,
                &self.blue.out,
                &self.red.out,
                &mut self.pixels,
            );
            target.copy_from_slice(&self.pixels[..rect.width]);
        }
    }

    fn prepare(&mut self, image: (usize, usize), area: (usize, usize)) {
        if self.sizes == Some((image, area)) {
            return;
        }
        // `row_to_rgb` va de dos en dos píxeles.
        let even = area.0.next_multiple_of(2);
        self.luma = PlaneScaler::new(image, (even, area.1));
        let image = (image.0 / 2, image.1 / 2);
        let area_half = (even / 2, area.1.div_ceil(2));
        self.blue = PlaneScaler::new(image, area_half);
        self.red = PlaneScaler::new(image, area_half);
        self.pixels.resize(even, 0);
        self.sizes = Some(((image.0 * 2, image.1 * 2), area));
    }
}

/// Ajusta un plano de la imagen, de fila en fila.
#[derive(Debug, Default)]
struct PlaneScaler {
    width: usize,
    columns: Axis,
    rows: Axis,
    sums: Vec<u32>,
    /// Última fila calculada.
    out: Vec<u8>,
}

impl PlaneScaler {
    fn new(image: (usize, usize), area: (usize, usize)) -> Self {
        Self {
            width: image.0,
            columns: Axis::new(image.0, area.0),
            rows: Axis::new(image.1, area.1),
            sums: vec![0; image.0],
            out: vec![0; area.0],
        }
    }

    fn row(&mut self, plane: &[u8], line: usize) {
        // Primero a lo alto: es lo que el procesador hace de muchos en muchos.
        let (first, weights) = self.rows.point(line);
        let sources = plane.chunks_exact(self.width).skip(first);
        self.sums.fill(0);
        for (source, &weight) in sources.zip(weights) {
            if weight == 0 {
                continue;
            }
            for (sum, &value) in self.sums.iter_mut().zip(source) {
                *sum += weight * u32::from(value);
            }
        }
        for sum in &mut self.sums {
            *sum >>= WEIGHT_BITS - EXTRA_BITS;
        }
        // Con el número de pesos fijo, el compilador quita el bucle interior.
        match self.columns.taps {
            1 => self.across::<1>(),
            2 => self.across::<2>(),
            3 => self.across::<3>(),
            4 => self.across::<4>(),
            _ => {
                for (x, out) in self.out.iter_mut().enumerate() {
                    let (first, weights) = self.columns.point(x);
                    *out = mix(weights, &self.sums[first..]);
                }
            }
        }
    }

    fn across<const TAPS: usize>(&mut self) {
        let (weights, _) = self.columns.weights.as_chunks::<TAPS>();
        for ((out, weights), &first) in self.out.iter_mut().zip(weights).zip(&self.columns.first) {
            *out = mix(weights, &self.sums[first..first + TAPS]);
        }
    }
}

#[inline]
fn mix(weights: &[u32], values: &[u32]) -> u8 {
    let sum: u32 = weights
        .iter()
        .zip(values)
        .map(|(weight, value)| weight * value)
        .sum();
    // Los pesos suman uno: no pasa de 255.
    ((sum + (1 << (WEIGHT_BITS + EXTRA_BITS - 1))) >> (WEIGHT_BITS + EXTRA_BITS)) as u8
}

/// Qué puntos de la imagen forman cada punto del área, y cuánto pesa cada uno.
#[derive(Debug, Default)]
struct Axis {
    first: Vec<usize>,
    /// `taps` por cada punto.
    weights: Vec<u32>,
    taps: usize,
}

impl Axis {
    fn new(from: usize, to: usize) -> Self {
        let ratio = from as f64 / to as f64;
        // Lo que cubre cada punto, o los dos vecinos al ampliar.
        let taps = if ratio > 1.0 {
            ratio.ceil() as usize + 1
        } else {
            2
        }
        .min(from);
        let mut axis = Self {
            first: Vec::with_capacity(to),
            weights: Vec::with_capacity(to * taps),
            taps,
        };
        for point in 0..to {
            let (start, end) = if ratio > 1.0 {
                (point as f64 * ratio, (point + 1) as f64 * ratio)
            } else {
                let center = (point as f64 + 0.5) * ratio - 0.5;
                let start = center.clamp(0.0, (from - 1) as f64);
                (start, start + 1.0)
            };
            let first = (start as usize).min(from - taps);
            let begin = axis.weights.len();
            let mut left = ONE;
            for source in first..first + taps {
                let source = source as f64;
                let covered = (end.min(source + 1.0) - start.max(source)).max(0.0);
                let weight = (covered / (end - start) * f64::from(ONE)).round() as u32;
                let weight = weight.min(left);
                left -= weight;
                axis.weights.push(weight);
            }
            // Lo que falte por el redondeo va al que más pesa.
            if let Some(heaviest) = axis.weights[begin..].iter_mut().max() {
                *heaviest += left;
            }
            axis.first.push(first);
        }
        axis
    }

    fn point(&self, index: usize) -> (usize, &[u32]) {
        let weights = &self.weights[index * self.taps..][..self.taps];
        (self.first[index], weights)
    }
}

#[cfg(test)]
mod tests {
    use sharedesktop_video::color::rgb_to_yuv;

    use super::*;

    fn rect(x: usize, y: usize, width: usize, height: usize) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn conserva_la_proporcion() {
        let image = (1280, 720);
        assert_eq!(fit(image, (1280, 720)), rect(0, 0, 1280, 720));
        assert_eq!(fit(image, (1920, 1080)), rect(0, 0, 1920, 1080));
        assert_eq!(fit(image, (1920, 1200)), rect(0, 60, 1920, 1080));
        assert_eq!(fit(image, (2000, 720)), rect(360, 0, 1280, 720));
        assert_eq!(fit(image, (0, 0)), rect(0, 0, 0, 0));
        assert_eq!(fit(image, (1, 1)), rect(0, 0, 1, 0));
        assert_eq!(fit((0, 0), (100, 100)).width, 0);
    }

    #[test]
    fn dibuja_con_bordes_a_cualquier_tamano() {
        let mut frame = I420Frame::new(64, 64).unwrap();
        let [y, u, v] = rgb_to_yuv([255, 255, 255]);
        let planes = frame.planes_mut();
        planes.y.fill(y);
        planes.u.fill(u);
        planes.v.fill(v);

        let mut scaler = Scaler::default();
        for (width, height) in [(64, 64), (100, 64), (64, 100), (200, 150), (33, 17), (1, 1)] {
            let mut out = vec![0x0012_3456; width * height];
            scaler.render(&frame, &mut out, (width, height));
            let area = fit((64, 64), (width, height));
            for (index, &pixel) in out.iter().enumerate() {
                let (x, y) = (index % width, index / width);
                let inside = (area.x..area.x + area.width).contains(&x)
                    && (area.y..area.y + area.height).contains(&y);
                let expected = if inside { 0x00FF_FFFF } else { 0 };
                assert_eq!(pixel, expected, "{x},{y} en {width}x{height}");
            }
        }
        scaler.render(&frame, &mut [], (0, 0));
    }

    #[test]
    fn a_tamano_real_no_mueve_pixeles() {
        let mut frame = I420Frame::new(64, 64).unwrap();
        for (index, value) in frame.planes_mut().y.iter_mut().enumerate() {
            *value = 16 + (index % 200) as u8;
        }
        frame.planes_mut().u.fill(128);
        frame.planes_mut().v.fill(128);
        let mut out = vec![0; 64 * 64];
        Scaler::default().render(&frame, &mut out, (64, 64));
        for (pixel, &luma) in out.iter().zip(frame.planes().y) {
            let mut expected = [0; 2];
            row_to_rgb(&[luma, luma], &[128], &[128], &mut expected);
            assert_eq!(*pixel, expected[0]);
        }
    }

    /// Una pantalla nueva del host mide lo que esta, menos el píxel de los lados impares.
    #[test]
    fn a_pantalla_completa_las_lineas_de_un_pixel_siguen_enteras() {
        let (width, height) = (1366, 768);
        let mut frame = I420Frame::new(width, height).unwrap();
        for (i, luma) in frame.planes_mut().y.iter_mut().enumerate() {
            *luma = if i % width % 2 == 0 { 16 } else { 235 };
        }
        frame.planes_mut().u.fill(128);
        frame.planes_mut().v.fill(128);
        for window in [(1366, 768), (1367, 768), (1366, 769), (1367, 769)] {
            let mut out = vec![7; window.0 * window.1];
            Scaler::default().render(&frame, &mut out, window);
            for line in out.chunks(window.0).take(height) {
                for (x, &pixel) in line.iter().take(width).enumerate() {
                    let gray = (pixel & 0xff) as u8;
                    assert!(
                        if x % 2 == 0 { gray < 4 } else { gray > 251 },
                        "{window:?} {x}: {gray}"
                    );
                }
                assert!(line[width..].iter().all(|&pixel| pixel == 0));
            }
            assert!(out[height * window.0..].iter().all(|&pixel| pixel == 0));
        }
        // Con dos píxeles de más ya se amplía.
        assert_eq!(fit((1366, 768), (1368, 770)).width, 1368);
    }

    #[test]
    fn los_pesos_cubren_toda_la_imagen_sin_salirse() {
        for (from, to) in [
            (1920, 1280),
            (1920, 1919),
            (1080, 607),
            (720, 1080),
            (64, 1),
            (1, 9),
            (2, 3),
        ] {
            let axis = Axis::new(from, to);
            for point in 0..to {
                let (first, weights) = axis.point(point);
                assert_eq!(weights.iter().sum::<u32>(), ONE, "{from} a {to}, {point}");
                assert!(first + weights.len() <= from);
            }
        }
    }

    #[test]
    fn al_reducir_promedia_en_lugar_de_saltarse_lineas() {
        // Líneas de un píxel, como los trazos de una letra pequeña.
        let mut frame = I420Frame::new(128, 128).unwrap();
        let planes = frame.planes_mut();
        for (index, value) in planes.y.iter_mut().enumerate() {
            *value = if index % 128 % 2 == 0 { 16 } else { 235 };
        }
        planes.u.fill(128);
        planes.v.fill(128);
        let mut out = vec![0; 64 * 64];
        Scaler::default().render(&frame, &mut out, (64, 64));
        // Con el píxel más cercano todo saldría negro.
        for pixel in out {
            assert!((0x78..=0x88).contains(&(pixel & 0xFF)), "{pixel:06x}");
        }
    }

    #[test]
    fn al_ampliar_pasa_poco_a_poco_de_un_color_al_otro() {
        let mut frame = I420Frame::new(64, 64).unwrap();
        for (index, value) in frame.planes_mut().y.iter_mut().enumerate() {
            *value = if index % 64 < 32 { 16 } else { 235 };
        }
        frame.planes_mut().u.fill(128);
        frame.planes_mut().v.fill(128);
        let mut out = vec![0; 256 * 256];
        Scaler::default().render(&frame, &mut out, (256, 256));
        let row: Vec<_> = out[..256].iter().map(|pixel| pixel & 0xFF).collect();
        assert!(row.is_sorted());
        assert_eq!((row[0], row[255]), (0, 255));
        assert!(
            row.iter()
                .filter(|&&value| value > 0 && value < 255)
                .count()
                >= 3
        );
    }
}
