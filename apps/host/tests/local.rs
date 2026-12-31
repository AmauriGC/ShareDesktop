//! Host y receptor reales, conectados en este equipo por un puerto libre.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{
    thread,
    time::{Duration, Instant},
};

use common::{accept, connect, listen, paired};
use sharedesktop_host::{Options as HostOptions, Pattern, serve_one};
use sharedesktop_protocol::{DisplayMode, FrameDone, Message, VideoFrame};
use sharedesktop_receiver::{Options as ReceiverOptions, Stage, run};
use sharedesktop_transport::{TlsTransport, Transport, TransportError, client_handshake};
use sharedesktop_video::{Content, Encoded, Encoder, I420Frame, OpenH264Encoder};

const MODE: DisplayMode = DisplayMode {
    width: 320,
    height: 180,
    refresh_mhz: 60_000,
};

fn pattern() -> Pattern {
    Pattern::new(MODE.width.into(), MODE.height.into()).unwrap()
}

/// Codifica imágenes grises como lo haría el host.
struct Video {
    encoder: OpenH264Encoder,
    image: I420Frame,
    sequence: u64,
}

impl Video {
    fn new() -> Self {
        let (width, height) = (MODE.width.into(), MODE.height.into());
        Self {
            encoder: OpenH264Encoder::new(width, height, 60.0, Content::Camera).unwrap(),
            image: I420Frame::new(width, height).unwrap(),
            sequence: 0,
        }
    }

    fn next(&mut self) -> VideoFrame {
        self.image.planes_mut().y.fill(50 + self.sequence as u8);
        let mut data = Vec::new();
        let encoded = self.encoder.encode(&self.image, &mut data).unwrap();
        let sequence = self.sequence;
        self.sequence += 1;
        VideoFrame {
            sequence,
            keyframe: encoded == Encoded::Frame { keyframe: true },
            data,
        }
    }

    fn next_keyframe(&mut self) -> VideoFrame {
        self.encoder.request_keyframe();
        self.next()
    }
}

/// Siguiente mensaje que no sea una confirmación, que se anota en `done`.
fn next_message(
    server: &mut TlsTransport,
    done: &mut Vec<FrameDone>,
) -> Result<Message, TransportError> {
    loop {
        match server.recv()? {
            Message::FrameDone(frame) => done.push(frame),
            message => return Ok(message),
        }
    }
}

/// Espera a que se confirme el último cuadro, se despide y comprueba que el
/// receptor no envió nada más.
fn say_goodbye(server: &mut TlsTransport, done: &mut Vec<FrameDone>, last: u64) {
    while done.last().is_none_or(|frame| frame.sequence < last) {
        match server.recv().unwrap() {
            Message::FrameDone(frame) => done.push(frame),
            other => panic!("{other:?}"),
        }
    }
    server
        .send(&Message::Bye {
            reason: "fin".into(),
        })
        .unwrap();
    let rest = next_message(server, done);
    assert!(matches!(rest, Err(TransportError::Closed)), "{rest:?}");
}

#[test]
fn saludo_120_cuadros_y_cierre_limpio() {
    let (host_store, store) = paired("saludo_120_cuadros_y_cierre_limpio");
    let (listener, addr) = listen();
    let options = HostOptions {
        max_frames: Some(120),
        ..HostOptions::default()
    };
    let host = thread::spawn(move || serve_one(&listener, &host_store, &mut pattern(), &options));
    let received = run(addr, &store, &ReceiverOptions::default()).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!((sent.frames, sent.skipped), (120, 0));
    let counters = received.counters;
    assert_eq!(counters.frames, 120);
    assert_eq!(
        (counters.gaps, counters.ignored, counters.decode_errors),
        (0, 0, 0)
    );
    assert!(received.stage(Stage::Receiver).is_some());
    // El host mide el total con su reloj. Los últimos pueden quedar sin confirmar.
    assert!(sent.stages.total.percentile(50).is_some());
    assert_eq!(received.reason, "fin de la transmisión");
}

#[test]
fn el_receptor_se_despide_mientras_llegan_cuadros() {
    let (host_store, store) = paired("el_receptor_se_despide_mientras_llegan_cuadros");
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        serve_one(
            &listener,
            &host_store,
            &mut pattern(),
            &HostOptions::default(),
        )
    });
    let options = ReceiverOptions {
        duration: Some(Duration::from_millis(500)),
        ..ReceiverOptions::default()
    };
    let received = run(addr, &store, &options).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!(sent.reason, "el receptor terminó");
    assert!(received.counters.frames > 0);
    assert_eq!(received.counters.gaps, 0);
}

#[test]
fn el_receptor_se_cierra_de_golpe() {
    let (host_store, store) = paired("el_receptor_se_cierra_de_golpe");
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        serve_one(
            &listener,
            &host_store,
            &mut pattern(),
            &HostOptions::default(),
        )
    });
    let mut client = connect(addr, &store);
    let accepted = client_handshake(&mut client, "prueba".into(), MODE).unwrap();
    assert!(accepted.is_test_image);
    client.recv().unwrap();
    drop(client);

    let start = Instant::now();
    let error = host.join().unwrap().unwrap_err();
    assert!(matches!(error, TransportError::Closed), "{error:?}");
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn el_host_se_cierra_de_golpe() {
    let (host_store, store) = paired("el_host_se_cierra_de_golpe");
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener, &host_store, MODE);
        server
            .send(&Message::VideoFrame(Video::new().next()))
            .unwrap();
    });
    let error = run(addr, &store, &ReceiverOptions::default()).unwrap_err();
    host.join().unwrap();
    assert!(matches!(error, TransportError::Closed), "{error:?}");
    assert_eq!(
        error.to_string(),
        "el otro equipo cerró la conexión sin despedirse"
    );
}

#[test]
fn un_salto_envia_una_sola_peticion_de_cuadro_clave() {
    let (host_store, store) = paired("un_salto_envia_una_sola_peticion_de_cuadro_clave");
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener, &host_store, MODE);
        let mut video = Video::new();
        // Se pierde el 1; el 2 y el 3 no sirven hasta el cuadro clave 4.
        let first = video.next();
        let _lost = video.next();
        let frames = [
            first,
            video.next(),
            video.next(),
            video.next_keyframe(),
            video.next(),
        ];
        for frame in frames {
            server.send(&Message::VideoFrame(frame)).unwrap();
        }
        let mut done = Vec::new();
        let request = next_message(&mut server, &mut done).unwrap();
        assert_eq!(request, Message::RequestKeyframe);
        say_goodbye(&mut server, &mut done, 5);
        // Los que no sirven también se confirman, sin contar como mostrados.
        let done: Vec<_> = done.iter().map(|d| (d.sequence, d.shown)).collect();
        assert_eq!(
            done,
            [(0, true), (2, false), (3, false), (4, true), (5, true)]
        );
    });
    let counters = run(addr, &store, &ReceiverOptions::default())
        .unwrap()
        .counters;
    host.join().unwrap();
    assert_eq!(counters.frames, 5);
    assert_eq!(
        (counters.gaps, counters.missing, counters.ignored),
        (1, 1, 2)
    );
    assert_eq!(counters.decode_errors, 0);
}

#[test]
fn un_cuadro_danado_no_cierra_el_receptor() {
    let (host_store, store) = paired("un_cuadro_danado_no_cierra_el_receptor");
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener, &host_store, MODE);
        let mut video = Video::new();
        let first = video.next();
        let mut damaged = video.next();
        damaged.data = (0..500_u32).map(|byte| (byte * 37 % 251) as u8).collect();
        let frames = [
            first,
            damaged,
            video.next(),
            video.next_keyframe(),
            video.next(),
        ];
        for frame in frames {
            server.send(&Message::VideoFrame(frame)).unwrap();
        }
        let mut done = Vec::new();
        let request = next_message(&mut server, &mut done).unwrap();
        assert_eq!(request, Message::RequestKeyframe);
        say_goodbye(&mut server, &mut done, 4);
        // Los que no sirven también se confirman, sin contar como mostrados.
        let done: Vec<_> = done.iter().map(|d| (d.sequence, d.shown)).collect();
        assert_eq!(
            done,
            [(0, true), (1, false), (2, false), (3, true), (4, true)]
        );
    });
    let received = run(addr, &store, &ReceiverOptions::default()).unwrap();
    host.join().unwrap();
    assert_eq!(received.reason, "fin");
    let counters = received.counters;
    assert_eq!(
        (counters.frames, counters.decode_errors, counters.ignored),
        (5, 1, 1)
    );
}
