use sharedesktop_video::{I420Frame, color::row_to_rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// Rectángulo más grande que cabe centrado y conserva la proporción.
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
    let (width, height) = if window_width * image_height <= window_height * image_width {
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

/// Convierte y escala con el píxel más cercano. Guarda sus búferes entre cuadros.
#[derive(Debug, Default)]
pub struct Scaler {
    row: Vec<u32>,
    columns: Vec<usize>,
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
        if rect.width != width {
            self.row.resize(width, 0);
            self.columns.clear();
            self.columns
                .extend((0..rect.width).map(|x| x * width / rect.width));
        }

        let bottom = rect.y + rect.height;
        out[..rect.y * window_width].fill(0);
        out[bottom * window_width..].fill(0);

        let planes = frame.planes();
        let half = width / 2;
        let mut previous = None;
        for line in 0..rect.height {
            let start = (rect.y + line) * window_width;
            let source = line * height / rect.height;
            if previous == Some(source) {
                // Al ampliar, varias filas seguidas son iguales.
                out.copy_within(start - window_width..start, start);
                continue;
            }
            previous = Some(source);

            let y = &planes.y[source * width..][..width];
            let u = &planes.u[source / 2 * half..][..half];
            let v = &planes.v[source / 2 * half..][..half];
            let target = &mut out[start..start + window_width];
            target[..rect.x].fill(0);
            target[rect.x + rect.width..].fill(0);
            let target = &mut target[rect.x..rect.x + rect.width];
            if rect.width == width {
                row_to_rgb(y, u, v, target);
            } else {
                row_to_rgb(y, u, v, &mut self.row);
                for (pixel, &column) in target.iter_mut().zip(&self.columns) {
                    *pixel = self.row[column];
                }
            }
        }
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
}
