//! Medición corta del códec. Sirve para comprobar si se compiló con NASM.
//!
//! `cargo run --release -p sharedesktop-video --example medir_codec`

use std::{error::Error, time::Instant};

use sharedesktop_video::{Content, Decoder, Encoder, I420Frame, OpenH264Decoder, OpenH264Encoder};

const FRAMES: usize = 240;

fn main() -> Result<(), Box<dyn Error>> {
    for (width, height) in [(1280, 720), (1920, 1080)] {
        let mut encoder = OpenH264Encoder::new(width, height, 60.0, Content::Camera)?;
        let mut decoder = OpenH264Decoder::new(width, height)?;
        let mut frame = I420Frame::new(width, height)?;
        let mut decoded = I420Frame::default();
        let mut data = Vec::new();
        let (mut encode_us, mut decode_us) = (Vec::new(), Vec::new());
        let mut bytes = 0;
        for index in 0..FRAMES {
            draw(&mut frame, index);
            let start = Instant::now();
            encoder.encode(&frame, &mut data)?;
            encode_us.push(start.elapsed().as_micros());
            bytes += data.len();
            let start = Instant::now();
            decoder.decode(&data, &mut decoded)?;
            decode_us.push(start.elapsed().as_micros());
        }
        let mbps = (bytes * 8 * 60 / FRAMES) as f64 / 1_000_000.0;
        println!("{width}x{height}: {mbps:.1} Mbps a 60 cuadros por segundo");
        for (name, times) in [
            ("codificar", &mut encode_us),
            ("decodificar", &mut decode_us),
        ] {
            times.sort_unstable();
            println!(
                "{width}x{height} {name}: p50 {:.2} ms, p99 {:.2} ms",
                times[FRAMES / 2] as f64 / 1000.0,
                times[FRAMES * 99 / 100] as f64 / 1000.0
            );
        }
    }
    Ok(())
}

/// Textura que se desplaza, para que haya movimiento que codificar.
fn draw(frame: &mut I420Frame, index: usize) {
    let width = frame.width();
    let planes = frame.planes_mut();
    for (row, line) in planes.y.chunks_exact_mut(width).enumerate() {
        for (column, value) in line.iter_mut().enumerate() {
            let x = column + index * 4;
            *value = (32 + ((x / 8) ^ (row / 8)) % 192) as u8;
        }
    }
    planes.u.fill(110);
    planes.v.fill(140);
}
