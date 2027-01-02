//! Compara los modos y los hilos de OpenH264 con el contenido real de una pantalla.
//!
//! `cargo run --release -p sharedesktop-host --example comparar_modos -- [PANTALLA] [SALTO...]`
//!
//! Reúne en memoria hasta 180 imágenes seguidas (unos 600 MB a 1920x1200) y pasa
//! las mismas por cada variante. Con SALTO 3 usa una de cada tres, que equivale a
//! un movimiento tres veces más rápido. Solo imprime números: no guarda ni muestra
//! ninguna imagen.

use std::{
    error::Error,
    time::{Duration, Instant},
};

use sharedesktop_host::screen_capture;
use sharedesktop_video::{
    Captured, Content, Decoder, Encoder, I420Frame, OpenH264Decoder, OpenH264Encoder, Wanted,
};

const FRAMES: usize = 180;
const TIME_LIMIT: Duration = Duration::from_secs(10);
const VARIANTS: [(&str, Content, usize); 4] = [
    ("cámara, 1 hilo", Content::Camera, 1),
    ("cámara, 4 hilos", Content::Camera, 4),
    ("pantalla, 1 hilo", Content::Screen, 1),
    ("pantalla, 4 hilos", Content::Screen, 4),
];

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let screen = args.next().map(|value| value.parse()).transpose()?;
    let mut steps = args
        .map(|value| value.parse::<usize>().map(|step| step.max(1)))
        .collect::<Result<Vec<_>, _>>()?;
    if steps.is_empty() {
        steps.push(1);
    }

    let mut source = screen_capture(None)?.open(screen.map_or(Wanted::Chosen, Wanted::Screen))?;
    let size = source.size();
    let mut images = Vec::new();
    let start = Instant::now();
    while images.len() < FRAMES && start.elapsed() < TIME_LIMIT {
        let captured = source.next(0, Duration::from_millis(50))?;
        if let (Captured::New(_), Some(image)) = (captured, source.image()) {
            images.push(image.clone());
        }
    }
    println!(
        "{} imágenes de {}x{} en {:.1} s",
        images.len(),
        size.0,
        size.1,
        start.elapsed().as_secs_f64()
    );

    for step in steps {
        println!("Salto {step}");
        let images: Vec<_> = images.iter().step_by(step).collect();
        for (name, content, threads) in VARIANTS {
            println!("  {name:<17} {}", measure(&images, content, threads, size)?);
        }
    }
    Ok(())
}

fn measure(
    images: &[&I420Frame],
    content: Content,
    threads: usize,
    size: (usize, usize),
) -> Result<String, Box<dyn Error>> {
    let mut encoder = OpenH264Encoder::with_threads(size.0, size.1, 60.0, content, threads)?;
    let mut decoder = OpenH264Decoder::new(size.0, size.1)?;
    let (mut data, mut decoded) = (Vec::new(), I420Frame::default());
    let (mut times, mut quality, mut bytes) = (Vec::new(), Vec::new(), 0);
    for image in images {
        let start = Instant::now();
        encoder.encode(image, &mut data)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        bytes += data.len();
        decoder.decode(&data, &mut decoded)?;
        quality.push(psnr(image.planes().y, decoded.planes().y));
    }
    // El primero es más lento y solo ocurre al conectarse.
    let first = times.first().copied().unwrap_or(f64::NAN);
    times.drain(..times.len().min(1));
    let mbps = (bytes * 8 * 60) as f64 / images.len().max(1) as f64 / 1_000_000.0;
    Ok(format!(
        "p50 {:5.2} | p99 {:5.2} | primero {first:5.1} ms | {mbps:4.1} Mbps a 60 | PSNR p1 {:.1} | p50 {:.1} dB",
        percentile(&mut times, 50),
        percentile(&mut times, 99),
        percentile(&mut quality, 1),
        percentile(&mut quality, 50),
    ))
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let error: u64 = a
        .iter()
        .zip(b)
        .map(|(&a, &b)| u64::from(a.abs_diff(b)).pow(2))
        .sum();
    // 99 dB representa una copia exacta.
    if error == 0 {
        return 99.0;
    }
    10.0 * (255.0_f64.powi(2) * a.len() as f64 / error as f64).log10()
}

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    values
        .get((values.len() * percent).div_ceil(100).saturating_sub(1))
        .copied()
        .unwrap_or(f64::NAN)
}
