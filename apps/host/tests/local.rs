//! Host y receptor reales, conectados en este equipo por un puerto libre.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    net::{SocketAddr, TcpListener},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_host::{Options as HostOptions, Pattern, serve_one};
use sharedesktop_protocol::{DisplayMode, Message, VideoFrame};
use sharedesktop_receiver::{Options as ReceiverOptions, Stage, run};
use sharedesktop_transport::{
    TcpTransport, Transport, TransportError, client_handshake, now_us, server_handshake,
};
use sharedesktop_video::{Content, Encoded, Encoder, I420Frame, OpenH264Encoder};

const MODE: DisplayMode = DisplayMode {
    width: 320,
    height: 180,
    refresh_mhz: 60_000,
};

fn pattern() -> Pattern {
    Pattern::new(MODE.width.into(), MODE.height.into()).unwrap()
}

fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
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
            timestamp_us: now_us(),
            sent_us: now_us(),
            keyframe: encoded == Encoded::Frame { keyframe: true },
            data,
        }
    }

    fn next_keyframe(&mut self) -> VideoFrame {
        self.encoder.request_keyframe();
        self.next()
    }
}

fn accept(listener: &TcpListener) -> TcpTransport {
    let mut server = TcpTransport::new(listener.accept().unwrap().0).unwrap();
    server_handshake(&mut server, |_| Ok(MODE)).unwrap();
    server
}

/// Se despide y comprueba que el receptor no envió nada más.
fn say_goodbye(server: &mut TcpTransport) {
    server
        .send(&Message::Bye {
            reason: "fin".into(),
        })
        .unwrap();
    assert!(matches!(server.recv(), Err(TransportError::Closed)));
}

#[test]
fn saludo_120_cuadros_y_cierre_limpio() {
    let (listener, addr) = listen();
    let options = HostOptions {
        max_frames: Some(120),
        ..HostOptions::default()
    };
    let host = thread::spawn(move || serve_one(&listener, &mut pattern(), &options));
    let received = run(addr, &ReceiverOptions::default()).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!((sent.frames, sent.skipped), (120, 0));
    let counters = received.counters;
    assert_eq!(counters.frames, 120);
    assert_eq!(
        (counters.gaps, counters.ignored, counters.decode_errors),
        (0, 0, 0)
    );
    assert!(received.stage(Stage::Total).is_some());
    assert_eq!(received.reason, "fin de la transmisión");
}

#[test]
fn el_receptor_se_despide_mientras_llegan_cuadros() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || serve_one(&listener, &mut pattern(), &HostOptions::default()));
    let options = ReceiverOptions {
        duration: Some(Duration::from_millis(500)),
    };
    let received = run(addr, &options).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!(sent.reason, "el receptor terminó");
    assert!(received.counters.frames > 0);
    assert_eq!(received.counters.gaps, 0);
}

#[test]
fn el_receptor_se_cierra_de_golpe() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || serve_one(&listener, &mut pattern(), &HostOptions::default()));
    let mut client = TcpTransport::connect(addr, Duration::from_secs(5)).unwrap();
    client_handshake(&mut client, "prueba".into(), MODE).unwrap();
    client.recv().unwrap();
    drop(client);

    let start = Instant::now();
    let error = host.join().unwrap().unwrap_err();
    assert!(matches!(error, TransportError::Closed), "{error:?}");
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn el_host_se_cierra_de_golpe() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener);
        server
            .send(&Message::VideoFrame(Video::new().next()))
            .unwrap();
    });
    let error = run(addr, &ReceiverOptions::default()).unwrap_err();
    host.join().unwrap();
    assert!(matches!(error, TransportError::Closed), "{error:?}");
    assert_eq!(
        error.to_string(),
        "el otro equipo cerró la conexión sin despedirse"
    );
}

#[test]
fn un_salto_envia_una_sola_peticion_de_cuadro_clave() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener);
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
        assert_eq!(server.recv().unwrap(), Message::RequestKeyframe);
        say_goodbye(&mut server);
    });
    let counters = run(addr, &ReceiverOptions::default()).unwrap().counters;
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
    let (listener, addr) = listen();
    let host = thread::spawn(move || {
        let mut server = accept(&listener);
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
        assert_eq!(server.recv().unwrap(), Message::RequestKeyframe);
        say_goodbye(&mut server);
    });
    let received = run(addr, &ReceiverOptions::default()).unwrap();
    host.join().unwrap();
    assert_eq!(received.reason, "fin");
    let counters = received.counters;
    assert_eq!(
        (counters.frames, counters.decode_errors, counters.ignored),
        (5, 1, 1)
    );
}
