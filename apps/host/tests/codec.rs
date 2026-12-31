//! La GPU falla y la sesión sigue con OpenH264. La GPU es falsa, salvo en la última
//! prueba, que se salta si no hay ninguna.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{
    io::{BufRead, BufReader},
    process::{Command as Process, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::Duration,
};

use common::{listen, paired};
use sharedesktop_control::{Controls, Event, QualityChange, Reporter};
use sharedesktop_host::{
    Codec, Hardware, Options as HostOptions, Pattern, Summary, hardware_encoder, serve_one,
};
use sharedesktop_receiver::{Options as ReceiverOptions, run};
use sharedesktop_video::{
    Content, Encoded, Encoder, EncoderSettings, I420Frame, OpenH264Encoder, VideoError,
};

/// Alguna GPU falsa ya falló en este proceso.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Codifica bien hasta que deja de hacerlo.
struct Failing {
    inner: OpenH264Encoder,
    left: usize,
}

impl Encoder for Failing {
    fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
        if self.left == 0 {
            FAILED.store(true, Ordering::Relaxed);
            // Un fallo puede dejar datos a medias.
            out.extend_from_slice(&[1, 2, 3]);
            return Err(VideoError::Codec("falsa GPU averiada".into()));
        }
        self.left -= 1;
        self.inner.encode(frame, out)
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }
}

fn fails_later(settings: &EncoderSettings) -> Result<Hardware, VideoError> {
    let inner = OpenH264Encoder::new(settings.width, settings.height, 60.0, Content::Camera)?;
    Ok((Box::new(Failing { inner, left: 20 }), "GPU falsa".into()))
}

fn never_starts(_: &EncoderSettings) -> Result<Hardware, VideoError> {
    Err(VideoError::Codec("no hay GPU".into()))
}

/// Sesión completa de un segundo. Comprueba que el receptor no pierde ni un cuadro.
fn session(test: &str, options: HostOptions) -> Summary {
    let (host_store, store) = paired(test);
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut pattern = Pattern::new(640, 360).unwrap();
        serve_one(&listener, &host_store, &mut pattern, &options)
    });
    let options = ReceiverOptions {
        duration: Some(Duration::from_secs(1)),
        reporter: Reporter::Silent,
        ..ReceiverOptions::default()
    };
    let received = run(addr, &store, &options).unwrap();
    let counters = received.counters;
    assert_eq!(
        (counters.gaps, counters.ignored, counters.decode_errors),
        (0, 0, 0)
    );
    assert!(counters.frames > 30, "{}", counters.frames);
    host.join().unwrap().unwrap()
}

#[test]
fn si_la_gpu_falla_a_mitad_se_sigue_sin_cortar() {
    let summary = session(
        "gpu-a-mitad",
        HostOptions {
            codec: Codec::Auto,
            hardware: fails_later,
            ..HostOptions::default()
        },
    );
    // El primero de cada codificador, y ninguno más.
    assert_eq!(summary.weights.requested.count, 2);
    assert_eq!(summary.weights.scene.count, 0);
    let encoder = summary.encoder;
    assert!(
        encoder.contains("GPU falsa") && encoder.contains("OpenH264"),
        "{encoder}"
    );
}

const HELPER: &str = "SHAREDESKTOP_PRUEBA_CANAL";
const BEGIN: &str = "EMPIEZA EL CANAL";
const END: &str = "ACABA EL CANAL";

/// No es una prueba: es un host con la GPU falsa que habla por la salida, en un proceso
/// aparte para poder leerla entera.
#[test]
#[ignore = "la lanza `con_control_solo_salen_eventos`"]
fn host_controlado() {
    static CREATED: AtomicUsize = AtomicUsize::new(0);
    fn counted(settings: &EncoderSettings) -> Result<Hardware, VideoError> {
        CREATED.fetch_add(1, Ordering::Relaxed);
        fails_later(settings)
    }
    if std::env::var_os(HELPER).is_none() {
        return;
    }
    let controls = Controls::default();
    let asking = controls.clone();
    let asker = thread::spawn(move || {
        while !FAILED.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(10));
        }
        asking.request_quality(QualityChange {
            mbps: Some(5),
            ..QualityChange::default()
        });
    });
    println!("\n{BEGIN}");
    let summary = session(
        "canal",
        HostOptions {
            codec: Codec::Gpu,
            hardware: counted,
            reporter: Reporter::Control,
            controls,
            ..HostOptions::default()
        },
    );
    println!("{END}");
    asker.join().unwrap();
    // El primero, el del fallo y el del cambio.
    assert_eq!(summary.weights.requested.count, 3);
    assert_eq!(CREATED.load(Ordering::Relaxed), 1);
}

#[test]
fn con_control_solo_salen_eventos() {
    let mut host = Process::new(std::env::current_exe().unwrap())
        .args(["host_controlado", "--exact", "--ignored", "--nocapture"])
        .env(HELPER, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let lines: Vec<String> = BufReader::new(host.stdout.take().unwrap())
        .lines()
        .map(Result::unwrap)
        .collect();
    let output = host.wait_with_output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{lines:#?}\n{errors}");
    // Por ahí se perdería.
    assert!(!errors.contains("GPU"), "{errors}");

    let begin = lines.iter().position(|line| line == BEGIN).unwrap();
    let end = lines.iter().position(|line| line == END).unwrap();
    let events: Vec<Event> = lines[begin + 1..end]
        .iter()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("no es JSON: {line}")))
        .collect();
    let encoders: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Encoder {
                nombre,
                gpu,
                motivo,
            } => Some((nombre.as_str(), *gpu, motivo.is_some())),
            _ => None,
        })
        .collect();
    assert_eq!(
        encoders,
        [
            ("GPU falsa", true, false),
            ("OpenH264 (procesador)", false, true)
        ]
    );
    let has = |pick: &dyn Fn(&Event) -> bool| events.iter().any(pick);
    assert!(has(
        &|event| matches!(event, Event::Notice { mensaje } if mensaje.contains("averiada"))
    ));
    assert!(has(&|event| matches!(
        event,
        Event::Quality { mbps: Some(5), .. }
    )));
}

#[test]
fn si_la_gpu_no_arranca_se_usa_el_procesador() {
    for codec in [Codec::Auto, Codec::Gpu] {
        let summary = session(
            "gpu-no-arranca",
            HostOptions {
                codec,
                hardware: never_starts,
                ..HostOptions::default()
            },
        );
        assert!(summary.encoder.starts_with("OpenH264"));
        assert!(summary.encoder.contains("no hay GPU"));
    }
}

#[test]
fn con_cpu_no_se_toca_la_gpu() {
    fn forbidden(_: &EncoderSettings) -> Result<Hardware, VideoError> {
        panic!("no debía pedirse");
    }
    let summary = session(
        "solo-cpu",
        HostOptions {
            codec: Codec::Cpu,
            hardware: forbidden,
            ..HostOptions::default()
        },
    );
    assert_eq!(summary.encoder, "OpenH264 (procesador)");
}

#[test]
fn una_sesion_con_la_gpu_de_verdad() {
    let settings = EncoderSettings {
        width: 640,
        height: 360,
        frames_per_second: 60.0,
        bitrate: 10_000_000,
        keyframe_interval: 60,
    };
    if let Err(error) = hardware_encoder(&settings) {
        println!("Prueba saltada, sin GPU: {error}");
        return;
    }
    let summary = session(
        "gpu-real",
        HostOptions {
            codec: Codec::Gpu,
            ..HostOptions::default()
        },
    );
    assert!(summary.encoder.starts_with("GPU"), "{}", summary.encoder);
    assert!(!summary.encoder.contains("OpenH264"), "{}", summary.encoder);
}
