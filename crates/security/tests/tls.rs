// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use rustls::{ClientConnection, NamedGroup, ServerConnection};
use sharedesktop_security::{
    Purpose, Store, client_config, peer_fingerprint, server_config, server_name,
};

#[test]
fn el_intercambio_de_claves_es_poscuantico() {
    let store =
        |name: &str| Store::open(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)).unwrap();
    let (host, receiver) = (store("tls-host"), store("tls-receptor"));
    let config = client_config(receiver.identity(), Purpose::Session).unwrap();
    let mut client = ClientConnection::new(config, server_name().unwrap()).unwrap();
    let config = server_config(host.identity(), Purpose::Session).unwrap();
    let mut server = ServerConnection::new(config).unwrap();

    let mut wire = Vec::new();
    while client.is_handshaking() || server.is_handshaking() {
        while client.wants_write() {
            client.write_tls(&mut wire).unwrap();
        }
        server.read_tls(&mut wire.as_slice()).unwrap();
        server.process_new_packets().unwrap();
        wire.clear();
        while server.wants_write() {
            server.write_tls(&mut wire).unwrap();
        }
        client.read_tls(&mut wire.as_slice()).unwrap();
        client.process_new_packets().unwrap();
        wire.clear();
    }
    let group = client.negotiated_key_exchange_group().unwrap();
    assert_eq!(group.name(), NamedGroup::X25519MLKEM768);
    assert_eq!(
        peer_fingerprint(&server),
        Some(receiver.identity().fingerprint())
    );
}
