//! Compara cuántos cuadros en vuelo convienen, con redes simuladas en este equipo.
//!
//! `cargo run --release -p sharedesktop-host --example red_simulada -- [SEGUNDOS] [EN_VUELO] [CODIFICADOR]`
//!
//! Sin EN_VUELO prueba varios límites. CODIFICADOR es cpu, si no se indica, o gpu.
//! No captura nada: usa una franja de ruido sobre un fondo detallado a 1920x1200. Solo imprime números. Las redes son una
//! aproximación: sirven para comparar límites entre sí, no para predecir un Wi-Fi.

// Solo se ejecuta a mano: un fallo de preparación puede detenerlo.
#![allow(clippy::unwrap_used)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::{thread, time::Duration};

use common::{Network, Noise, listen, paired, slow_proxy};
use sharedesktop_host::{Codec, Options, serve_one};
use sharedesktop_receiver::{Options as ReceiverOptions, run};
use sharedesktop_video::Content;

/// Nombre, Mbps y, en ms, cada cuánto se detiene y cuánto dura la pausa.
type Case = (&'static str, f64, Option<(u64, u64)>);

const NETWORKS: [Case; 3] = [
    ("buena, 100 Mbps", 100.0, None),
    ("con pausas de 80 ms", 100.0, Some((1000, 80))),
    ("lenta, 8 Mbps", 8.0, None),
];
const UNLIMITED: usize = usize::MAX;

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().map_or(5, |value| value.parse().unwrap());
    let limits = args.next().map_or(vec![3, 4, 6, UNLIMITED], |value| {
        vec![value.parse().unwrap()]
    });
    let codec = match args.next().as_deref() {
        Some("gpu") => Codec::Gpu,
        _ => Codec::Cpu,
    };
    for (name, mbps, pauses) in NETWORKS {
        println!("{name}");
        for &limit in &limits {
            let network = Network {
                bytes_per_second: mbps * 125_000.0,
                latency: Duration::from_millis(3),
                pauses: pauses.map(|(every, length)| {
                    (Duration::from_millis(every), Duration::from_millis(length))
                }),
            };
            measure(network, limit, seconds, codec);
        }
    }
}

fn measure(network: Network, limit: usize, seconds: u64, codec: Codec) {
    let (host_store, store) = paired("red-simulada");
    let (listener, addr) = listen();
    let proxy = slow_proxy(addr, network);
    let host = thread::spawn(move || {
        let options = Options {
            max_in_flight: limit,
            content: Content::Screen,
            codec,
            ..Options::default()
        };
        let mut source = Noise::new(1920, 1200, 100).with_background();
        serve_one(&listener, &host_store, &mut source, &options).unwrap()
    });
    let options = ReceiverOptions {
        duration: Some(Duration::from_secs(seconds)),
        ..ReceiverOptions::default()
    };
    let received = run(proxy, &store, &options).unwrap();
    let sent = host.join().unwrap();
    let ms = |us: Option<u64>| us.unwrap_or(0) as f64 / 1000.0;
    let total = &sent.stages.total;
    let limit = if limit == UNLIMITED {
        "sin límite de cantidad".into()
    } else {
        format!("{limit} en vuelo")
    };
    println!(
        "  {limit:<22} {:5.1} por segundo | total p50 {:6.1} p99 {:6.1} máx {:6.1} ms | omitidos: codificar {:3}, red {:3} | {:4.1} Mbps",
        received.counters.frames as f64 / seconds as f64,
        ms(total.percentile(50)),
        ms(total.percentile(99)),
        ms(total.max_us()),
        sent.omitted_encoding,
        sent.omitted_network,
        received.mbps,
    );
    print!("{}", sent.weights);
}
