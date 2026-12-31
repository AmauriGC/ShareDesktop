//! El retraso con una red que no da abasto o que se detiene a ratos.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{thread, time::Duration};

use common::{Network, Noise, listen, paired, slow_proxy};
use sharedesktop_host::{Options as HostOptions, Summary, serve_one};
use sharedesktop_receiver::{Options as ReceiverOptions, run};

fn share_through(network: Network, test: &str, seconds: u64) -> Summary {
    let (host_store, store) = paired(test);
    let (listener, addr) = listen();
    let proxy = slow_proxy(addr, network);
    let host = thread::spawn(move || {
        let mut noise = Noise::new(320, 180, 60);
        serve_one(&listener, &host_store, &mut noise, &HostOptions::default())
    });
    let options = ReceiverOptions {
        duration: Some(Duration::from_secs(seconds)),
        ..ReceiverOptions::default()
    };
    let received = run(proxy, &store, &options).unwrap();
    let counters = received.counters;
    // Lo que no cabe se omite antes de codificar: no se pierde nada ya codificado.
    assert_eq!(
        (counters.gaps, counters.ignored, counters.decode_errors),
        (0, 0, 0)
    );
    host.join().unwrap().unwrap()
}

fn ms(us: Option<u64>) -> u64 {
    us.unwrap() / 1000
}

#[test]
fn una_red_lenta_baja_los_cuadros_y_no_acumula_retraso() {
    let network = Network {
        bytes_per_second: 240_000.0,
        latency: Duration::from_millis(5),
        pauses: None,
    };
    let summary = share_through(network, "red-lenta", 6);
    println!("{}{}", summary.weights, summary.stages);
    let total = &summary.stages.total;
    assert!(summary.omitted_network > 60, "{}", summary.omitted_network);
    assert!(summary.frames > 20, "{}", summary.frames);
    // Sin límite, en 6 s se acumularían varios segundos.
    assert!(ms(total.max_us()) < 1000, "{} ms", ms(total.max_us()));
}

#[test]
fn tras_cada_pausa_se_vuelve_a_la_imagen_actual() {
    let pause = Duration::from_millis(300);
    let network = Network {
        bytes_per_second: 5_000_000.0,
        latency: Duration::from_millis(5),
        pauses: Some((Duration::from_millis(1500), pause)),
    };
    let summary = share_through(network, "red-con-pausas", 6);
    println!("{}{}", summary.weights, summary.stages);
    let total = &summary.stages.total;
    // Al menos tres pausas de unos 18 turnos, menos los que caben en vuelo.
    assert!(summary.omitted_network >= 15, "{}", summary.omitted_network);
    assert!(ms(total.percentile(50)) < 100);
    assert!(ms(total.max_us()) < 700, "{} ms", ms(total.max_us()));
}
