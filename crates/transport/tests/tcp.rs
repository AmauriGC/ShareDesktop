// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, MAX_CONTROL_LEN, ProtocolError};
use sharedesktop_transport::{
    HANDSHAKE_TIMEOUT, TcpTransport, Transport, TransportError, client_handshake, server_handshake,
};

const MODE: DisplayMode = DisplayMode {
    width: 1280,
    height: 720,
    refresh_mhz: 60_000,
};

fn pair() -> (TcpStream, TcpTransport) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    (client, TcpTransport::new(server).unwrap())
}

#[test]
fn saludo_correcto() {
    let (client, mut server) = pair();
    let client = thread::spawn(move || {
        let mut client = TcpTransport::new(client).unwrap();
        client_handshake(&mut client, "prueba".into(), MODE)
    });
    let (hello, _) = server_handshake(&mut server, |hello| Ok(hello.mode)).unwrap();
    assert_eq!(hello.name, "prueba");
    assert_eq!(client.join().unwrap().unwrap(), MODE);
}

#[test]
fn version_distinta_recibe_reject_con_motivo() {
    let (mut client, mut server) = pair();
    // Hello de la versión 3, con un contenido que la versión 2 no entiende.
    client.write_all(&[1, 0, 0, 0, 4, 0, 3, 255, 255]).unwrap();
    let result = server_handshake(&mut server, |hello| Ok(hello.mode));
    assert!(matches!(
        result,
        Err(TransportError::Protocol(ProtocolError::UnsupportedVersion(
            3
        )))
    ));
    drop(server);

    let mut reply = Vec::new();
    client.read_to_end(&mut reply).unwrap();
    assert_eq!(reply[0], 3);
    let reason = String::from_utf8_lossy(&reply[6..]);
    assert_eq!(
        reason,
        "versión de protocolo 3 no compatible; se necesita la 2"
    );
}

#[test]
fn reject_llega_al_receptor_como_error() {
    let (client, mut server) = pair();
    let host = thread::spawn(move || {
        server.recv().unwrap();
        server
            .send(&sharedesktop_protocol::Message::Reject {
                reason: "ocupado".into(),
            })
            .unwrap();
    });
    let mut client = TcpTransport::new(client).unwrap();
    let result = client_handshake(&mut client, "prueba".into(), MODE);
    assert!(matches!(result, Err(TransportError::Rejected(reason)) if reason == "ocupado"));
    host.join().unwrap();
}

#[test]
fn saludo_lento_se_corta_en_el_plazo_total() {
    let (mut client, mut server) = pair();
    // Un byte cada 500 ms: ninguna lectura suelta agota el plazo.
    let slow = thread::spawn(move || {
        for byte in [1, 0, 0, 0, 200].into_iter().chain([0; 60]) {
            if client.write_all(&[byte]).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(500));
        }
    });
    let start = Instant::now();
    let result = server_handshake(&mut server, |hello| Ok(hello.mode));
    assert!(matches!(result, Err(TransportError::Timeout)), "{result:?}");
    assert!(start.elapsed() >= HANDSHAKE_TIMEOUT - Duration::from_millis(100));
    assert!(start.elapsed() < HANDSHAKE_TIMEOUT + Duration::from_secs(2));
    drop(server);
    slow.join().unwrap();
}

#[test]
fn longitud_excesiva_cierra_con_error() {
    let (mut client, mut server) = pair();
    let len = u32::try_from(MAX_CONTROL_LEN + 1).unwrap().to_be_bytes();
    client
        .write_all(&[1, len[0], len[1], len[2], len[3]])
        .unwrap();
    assert!(matches!(
        server.recv(),
        Err(TransportError::Protocol(ProtocolError::TooLong { .. }))
    ));
}

#[test]
fn cierre_a_mitad_de_un_mensaje() {
    let (mut client, mut server) = pair();
    client.write_all(&[8, 0, 0, 0, 10, 1]).unwrap();
    drop(client);
    assert!(matches!(server.recv(), Err(TransportError::Closed)));
}
