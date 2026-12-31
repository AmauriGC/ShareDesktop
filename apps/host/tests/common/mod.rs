//! Identidades temporales y conexiones cifradas para las pruebas.

// Cada archivo de pruebas usa solo una parte.
#![allow(dead_code)]

use std::{
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

use sharedesktop_protocol::DisplayMode;
use sharedesktop_security::{Permission, Purpose, Store};
use sharedesktop_transport::{TlsTransport, Transport, receive_hello, send_welcome};

pub fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

/// Equipo nuevo, sin emparejar con nadie.
pub fn store(test: &str, name: &str) -> Store {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("host")
        .join(test)
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    Store::open(dir).unwrap()
}

/// `receiver` puede ver la pantalla de `host`.
pub fn trust(host: &Store, receiver: &Store, addr: Option<SocketAddr>) {
    let (host_id, receiver_id) = (host.identity(), receiver.identity());
    host.add(
        receiver_id.fingerprint(),
        "receptor",
        None,
        Permission::CanViewUs,
    )
    .unwrap();
    receiver
        .add(
            host_id.fingerprint(),
            "host",
            addr.map(|addr| addr.to_string()),
            Permission::WeCanView,
        )
        .unwrap();
}

/// Un host y un receptor ya emparejados.
pub fn paired(test: &str) -> (Store, Store) {
    let (host, receiver) = (store(test, "host"), store(test, "receptor"));
    trust(&host, &receiver, None);
    (host, receiver)
}

pub fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

pub fn connect(addr: SocketAddr, store: &Store) -> TlsTransport {
    let stream = TcpStream::connect(addr).unwrap();
    TlsTransport::connect(stream, store.identity(), Purpose::Session, deadline()).unwrap()
}

/// Host hecho a mano: acepta y completa el saludo.
pub fn accept(listener: &TcpListener, store: &Store, mode: DisplayMode) -> TlsTransport {
    let stream = listener.accept().unwrap().0;
    let mut server =
        TlsTransport::accept(stream, store.identity(), Purpose::Session, deadline()).unwrap();
    receive_hello(&mut server).unwrap();
    send_welcome(&mut server, mode).unwrap();
    server.set_deadline(None);
    server
}
