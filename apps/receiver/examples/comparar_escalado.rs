//! Compara lo que cuesta ajustar la imagen a la ventana: con el píxel más cercano, como
//! se hacía antes, y suavizada. No abre ventanas ni captura la pantalla.

#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use sharedesktop_receiver::Scaler;
use sharedesktop_video::{I420Frame, color::row_to_rgb};

const TIME_PER_CASE: Duration = Duration::from_secs(2);

fn main() {
    for (image, window) in [
        ((1920, 1080), (1280, 720)),
        ((1920, 1080), (1728, 972)),
        ((1920, 1200), (1632, 1020)),
        ((1920, 1080), (2560, 1440)),
        ((1920, 1080), (1920, 1080)),
    ] {
        let mut frame = I420Frame::new(image.0, image.1).unwrap();
        for (index, value) in frame.planes_mut().y.iter_mut().enumerate() {
            *value = 16 + (index * 7919 % 219) as u8;
        }
        let mut out = vec![0; window.0 * window.1];
        let mut row = vec![0; image.0];
        let nearest = measure(|| nearest(&frame, &mut out, window, &mut row));
        let mut scaler = Scaler::default();
        let smooth = measure(|| scaler.render(&frame, &mut out, window));
        println!(
            "{}x{} a {}x{} | cercano p50 {:.2} p99 {:.2} ms | suavizado p50 {:.2} p99 {:.2} ms",
            image.0, image.1, window.0, window.1, nearest.0, nearest.1, smooth.0, smooth.1
        );
    }
}

fn measure(mut run: impl FnMut()) -> (f64, f64) {
    let start = Instant::now();
    let mut times = Vec::new();
    while start.elapsed() < TIME_PER_CASE {
        let begin = Instant::now();
        run();
        times.push(begin.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], times[times.len() * 99 / 100])
}

fn nearest(frame: &I420Frame, out: &mut [u32], window: (usize, usize), row: &mut [u32]) {
    let (width, height) = (frame.width(), frame.height());
    let planes = frame.planes();
    for (line, target) in out.chunks_exact_mut(window.0).enumerate() {
        let source = line * height / window.1;
        let y = &planes.y[source * width..][..width];
        let u = &planes.u[source / 2 * (width / 2)..][..width / 2];
        let v = &planes.v[source / 2 * (width / 2)..][..width / 2];
        row_to_rgb(y, u, v, row);
        for (x, pixel) in target.iter_mut().enumerate() {
            *pixel = row[x * width / window.0];
        }
    }
}
