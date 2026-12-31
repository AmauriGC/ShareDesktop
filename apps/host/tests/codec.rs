//! La GPU falla y la sesión sigue con OpenH264. La GPU es falsa, salvo en la última
//! prueba, que se salta si no hay ninguna.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{thread, time::Duration};

use common::{listen, paired};
use sharedesktop_host::{
    Codec, Hardware, Options as HostOptions, Pattern, Summary, hardware_encoder, serve_one,
};
use sharedesktop_receiver::{Options as ReceiverOptions, run};
use sharedesktop_video::{
    Content, Encoded, Encoder, EncoderSettings, I420Frame, OpenH264Encoder, VideoError,
};

/// Codifica bien hasta que deja de hacerlo.
struct Failing {
    inner: OpenH264Encoder,
    left: usize,
}

impl Encoder for Failing {
    fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
        if self.left == 0 {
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
