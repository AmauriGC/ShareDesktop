//! Host y receptor reales, conectados en este equipo por un puerto libre.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    net::{SocketAddr, TcpListener},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_host::{Options as HostOptions, serve_one};
use sharedesktop_protocol::{DisplayMode, Message, VideoFrame};
use sharedesktop_receiver::{Options as ReceiverOptions, run};
use sharedesktop_transport::{
    TcpTransport, Transport, TransportError, client_handshake, now_us, server_handshake,
};

const MODE: DisplayMode = DisplayMode {
    width: 1920,
    height: 1080,
    refresh_mhz: 60_000,
};

fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

fn frame(sequence: u64, keyframe: bool) -> Message {
    Message::VideoFrame(VideoFrame {
        sequence,
        timestamp_us: now_us(),
        keyframe,
        data: vec![0; 100],
    })
}

#[test]
fn saludo_120_cuadros_y_cierre_limpio() {
    let (listener, addr) = listen();
    let options = HostOptions {
        max_frames: Some(120),
    };
    let host = thread::spawn(move || serve_one(&listener, &options));
    let received = run(addr, &ReceiverOptions::default()).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!(sent.frames, 120);
    assert_eq!(received.frames, 120);
    assert_eq!((received.gaps, received.ignored), (0, 0));
    assert_eq!(received.reason, "fin de la transmisión");
}

#[test]
fn el_receptor_se_despide_mientras_llegan_cuadros() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || serve_one(&listener, &HostOptions::default()));
    let options = ReceiverOptions {
        duration: Some(Duration::from_millis(500)),
    };
    let received = run(addr, &options).unwrap();
    let sent = host.join().unwrap().unwrap();

    assert_eq!(sent.reason, "el receptor terminó");
    assert!(received.frames > 0);
    assert_eq!(received.gaps, 0);
}

#[test]
fn el_receptor_se_cierra_de_golpe() {
    let (listener, addr) = listen();
    let host = thread::spawn(move || serve_one(&listener, &HostOptions::default()));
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
        let mut server = TcpTransport::new(listener.accept().unwrap().0).unwrap();
        server_handshake(&mut server, |hello| hello.mode).unwrap();
        server.send(&frame(0, true)).unwrap();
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
        let mut server = TcpTransport::new(listener.accept().unwrap().0).unwrap();
        server_handshake(&mut server, |hello| hello.mode).unwrap();
        // Se pierde el 1; el 2 y el 3 no sirven hasta el cuadro clave 4.
        for (sequence, keyframe) in [(0, true), (2, false), (3, false), (4, true), (5, false)] {
            server.send(&frame(sequence, keyframe)).unwrap();
        }
        assert_eq!(server.recv().unwrap(), Message::RequestKeyframe);
        server
            .send(&Message::Bye {
                reason: "fin".into(),
            })
            .unwrap();
        // Después solo puede llegar el cierre.
        assert!(matches!(server.recv(), Err(TransportError::Closed)));
    });
    let received = run(addr, &ReceiverOptions::default()).unwrap();
    host.join().unwrap();
    assert_eq!(received.frames, 5);
    assert_eq!(
        (received.gaps, received.missing, received.ignored),
        (1, 1, 2)
    );
}
