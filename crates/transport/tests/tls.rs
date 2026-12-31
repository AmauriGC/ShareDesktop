//! Conexión cifrada y emparejamiento, con identidades temporales.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{Message, VideoFrame};
use sharedesktop_security::{
    ATTEMPTS, Code, Exchange, Offer, PairingContext, Permission, Purpose, Side, Store,
};
use sharedesktop_transport::{
    PairingError, TlsTransport, Transport, TransportError, pair_with_host, pair_with_receiver,
};

const CODE: &str = "024680";

fn store(test: &str, name: &str) -> Store {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("tls")
        .join(test)
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    Store::open(dir).unwrap()
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn sockets() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (client, listener.accept().unwrap().0)
}

/// Host y receptor conectados por TLS.
fn connected(host: &Store, receiver: &Store, purpose: Purpose) -> (TlsTransport, TlsTransport) {
    let (client, server) = sockets();
    let host = host.clone();
    let accepting = thread::spawn(move || {
        TlsTransport::accept(server, host.identity(), purpose, deadline()).unwrap()
    });
    let client = TlsTransport::connect(client, receiver.identity(), purpose, deadline()).unwrap();
    (accepting.join().unwrap(), client)
}

fn offer() -> Arc<Mutex<Offer>> {
    let code = Code::parse(CODE).unwrap();
    Arc::new(Mutex::new(Offer::new(code, Instant::now())))
}

type Outcome = Result<String, PairingError>;

fn pair(
    host: &Store,
    receiver: &Store,
    offer: &Arc<Mutex<Offer>>,
    code: &str,
) -> (Outcome, Outcome) {
    let (server, client) = connected(host, receiver, Purpose::Pairing);
    let (host, offer) = (host.clone(), Arc::clone(offer));
    let host = thread::spawn(move || pair_with_receiver(server, &host, &offer, "el host"));
    let code = Code::parse(code).unwrap();
    let result = pair_with_host(client, receiver, &code, "el receptor", "127.0.0.1:1".into());
    (host.join().unwrap(), result)
}

fn trust(host: &Store, receiver: &Store) -> (bool, bool) {
    let known = |store: &Store, other: &Store, permission| {
        let peer = other.identity().fingerprint();
        store.find(peer, permission).unwrap().is_some()
    };
    (
        known(host, receiver, Permission::CanViewUs),
        known(receiver, host, Permission::WeCanView),
    )
}

#[test]
fn cada_lado_ve_la_identidad_del_otro_y_el_mismo_canal() {
    let (host, receiver) = (store("identidad", "host"), store("identidad", "receptor"));
    let (server, client) = connected(&host, &receiver, Purpose::Session);
    assert_eq!(server.peer(), receiver.identity().fingerprint());
    assert_eq!(client.peer(), host.identity().fingerprint());
    assert_eq!(server.channel(), client.channel());
    let (other, _client) = connected(&host, &receiver, Purpose::Session);
    assert_ne!(server.channel(), other.channel());
}

#[test]
fn una_sesion_no_sirve_para_emparejar_ni_al_reves() {
    let (host, receiver) = (store("proposito", "host"), store("proposito", "receptor"));
    for (server_purpose, client_purpose) in [
        (Purpose::Session, Purpose::Pairing),
        (Purpose::Pairing, Purpose::Session),
    ] {
        let (client, server) = sockets();
        let host = host.clone();
        let accepting = thread::spawn(move || {
            TlsTransport::accept(server, host.identity(), server_purpose, deadline()).map(|_| ())
        });
        let result = TlsTransport::connect(client, receiver.identity(), client_purpose, deadline());
        assert!(matches!(
            result.map(|_| ()),
            Err(TransportError::PurposeMismatch)
        ));
        assert!(matches!(
            accepting.join().unwrap(),
            Err(TransportError::PurposeMismatch)
        ));
    }
}

#[test]
fn quien_no_habla_tls_se_corta_en_el_plazo() {
    let host = store("mudo", "host");
    for bytes in [
        &b""[..],
        b"GET / HTTP/1.1\r\n\r\n",
        &[1, 0, 0, 0, 4, 0, 2, 9, 9],
    ] {
        let (mut client, server) = sockets();
        client.write_all(bytes).unwrap();
        let start = Instant::now();
        let limit = start + Duration::from_millis(300);
        let result = TlsTransport::accept(server, host.identity(), Purpose::Session, limit);
        assert!(result.is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}

#[test]
fn alterar_un_byte_cierra_la_conexion() {
    let (host, receiver) = (store("alterar", "host"), store("alterar", "receptor"));
    let (client, middle_a) = sockets();
    let (middle_b, server) = sockets();
    let accepting = thread::spawn(move || {
        TlsTransport::accept(server, host.identity(), Purpose::Session, deadline()).unwrap()
    });
    let damage = Arc::new(AtomicBool::new(false));
    let back = forward(&middle_b, &middle_a, Arc::default());
    let forth = forward(&middle_a, &middle_b, Arc::clone(&damage));
    let mut client =
        TlsTransport::connect(client, receiver.identity(), Purpose::Session, deadline()).unwrap();
    let mut server = accepting.join().unwrap();
    client.send(&Message::Ping { timestamp_us: 1 }).unwrap();
    server.recv().unwrap();

    damage.store(true, Ordering::SeqCst);
    client.send(&Message::Ping { timestamp_us: 2 }).unwrap();
    let error = server.recv().unwrap_err();
    assert!(matches!(error, TransportError::Tls(_)), "{error:?}");
    // El otro lado se entera por la alerta.
    let error = client.recv().unwrap_err();
    assert!(matches!(error, TransportError::Tls(_)), "{error:?}");
    drop((client, server));
    back.join().unwrap();
    forth.join().unwrap();
}

/// Reenvía todo igual, salvo un byte de cada bloque mientras `damage` sea verdadero.
fn forward(from: &TcpStream, to: &TcpStream, damage: Arc<AtomicBool>) -> thread::JoinHandle<()> {
    let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
    thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(read) = from.read(&mut buf) {
            if read == 0 {
                break;
            }
            // Los 5 primeros son la cabecera del registro TLS, con su longitud.
            if damage.load(Ordering::SeqCst) {
                buf[10] ^= 1;
            }
            if to.write_all(&buf[..read]).is_err() {
                break;
            }
        }
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    })
}

#[test]
fn emparejar_guarda_a_cada_uno_con_su_permiso() {
    let (host, receiver) = (store("bien", "host"), store("bien", "receptor"));
    let offer = offer();
    let (at_host, at_receiver) = pair(&host, &receiver, &offer, CODE);
    assert_eq!(at_host.unwrap(), "el receptor");
    assert_eq!(at_receiver.unwrap(), "el host");
    assert_eq!(trust(&host, &receiver), (true, true));
    // Ver una pantalla no da derecho a que vean la propia.
    assert_eq!(trust(&receiver, &host), (false, false));

    // El mismo código no vale para otro equipo.
    let other = store("bien", "otro");
    let (at_host, at_other) = pair(&host, &other, &offer, CODE);
    assert!(matches!(at_host, Err(PairingError::Expired)));
    assert!(
        matches!(at_other, Err(PairingError::Expired)),
        "{at_other:?}"
    );
    assert_eq!(trust(&host, &other), (false, false));
}

#[test]
fn el_tercer_fallo_anula_el_codigo() {
    let (host, receiver) = (store("fallos", "host"), store("fallos", "receptor"));
    let offer = offer();
    for _ in 0..ATTEMPTS {
        let (at_host, at_receiver) = pair(&host, &receiver, &offer, "111111");
        assert!(matches!(at_host, Err(PairingError::WrongCode)));
        assert!(matches!(at_receiver, Err(PairingError::WrongCode)));
    }
    let (_, at_receiver) = pair(&host, &receiver, &offer, CODE);
    assert!(matches!(at_receiver, Err(PairingError::Expired)));
    assert_eq!(trust(&host, &receiver), (false, false));
}

#[test]
fn cortar_a_mitad_gasta_un_intento() {
    let (host, receiver) = (store("cortar", "host"), store("cortar", "receptor"));
    let offer = offer();
    for left in (0..ATTEMPTS).rev() {
        let (server, mut client) = connected(&host, &receiver, Purpose::Pairing);
        let (host, shared) = (host.clone(), Arc::clone(&offer));
        let running = thread::spawn(move || pair_with_receiver(server, &host, &shared, "el host"));
        let context = PairingContext {
            host: client.peer(),
            receiver: receiver.identity().fingerprint(),
            channel: client.channel(),
        };
        let (_, key) = Exchange::start(Side::Receiver, &Code::parse(CODE).unwrap(), context);
        client.send(&Message::PairKey(key)).unwrap();
        // Recibe la respuesta del host y se va sin confirmar.
        client.recv().unwrap();
        drop(client);
        assert!(running.join().unwrap().is_err());
        assert_eq!(offer.lock().unwrap().attempts_left(), left);
    }
}

/// Alguien en la red que hace de host para el receptor y de receptor para el
/// host. Reenvía los mensajes de emparejamiento, que son los correctos.
#[test]
fn un_intermediario_no_logra_emparejarse() {
    let (host, receiver) = (store("medio", "host"), store("medio", "receptor"));
    let attacker = store("medio", "intermediario");
    let offer = offer();
    let (server, mut to_host) = connected(&host, &attacker, Purpose::Pairing);
    let (mut to_receiver, client) = connected(&attacker, &receiver, Purpose::Pairing);
    let at_host = {
        let (host, offer) = (host.clone(), Arc::clone(&offer));
        thread::spawn(move || pair_with_receiver(server, &host, &offer, "el host"))
    };
    let at_receiver = {
        let receiver = receiver.clone();
        thread::spawn(move || {
            let code = Code::parse(CODE).unwrap();
            pair_with_host(client, &receiver, &code, "el receptor", String::new())
        })
    };
    loop {
        let Ok(message) = to_receiver.recv() else {
            break;
        };
        to_host.send(&message).unwrap();
        let Ok(message) = to_host.recv() else { break };
        to_receiver.send(&message).unwrap();
        if matches!(message, Message::Reject { .. }) {
            break;
        }
    }
    drop((to_host, to_receiver));
    assert!(matches!(
        at_host.join().unwrap(),
        Err(PairingError::WrongCode)
    ));
    assert!(matches!(
        at_receiver.join().unwrap(),
        Err(PairingError::WrongCode)
    ));
    for (a, b) in [
        (&host, &attacker),
        (&attacker, &receiver),
        (&host, &receiver),
    ] {
        assert_eq!(trust(a, b), (false, false));
    }
}

fn big_frame(sequence: u64) -> Message {
    Message::VideoFrame(VideoFrame {
        sequence,
        keyframe: false,
        data: (0..300_000_u32)
            .map(|i| (i ^ sequence as u32) as u8)
            .collect(),
    })
}

/// Los dos envían y reciben a la vez, y cambian las claves en plena transmisión.
#[test]
fn leer_y_escribir_a_la_vez_con_cambios_de_clave() {
    const FRAMES: u64 = 60;
    let (host, receiver) = (store("duplex", "host"), store("duplex", "receptor"));
    let (server, mut client) = connected(&host, &receiver, Purpose::Session);
    let mut host_reader = server.try_clone().unwrap();
    let mut client_writer = client.try_clone().unwrap();
    for transport in [&mut *host_reader, &mut *client_writer, &mut client] {
        transport.set_deadline(None);
    }
    let mut server = server;
    server.set_deadline(None);

    let video = thread::spawn(move || {
        for sequence in 0..FRAMES {
            if sequence % 10 == 3 {
                server.refresh_keys().unwrap();
            }
            server.send(&big_frame(sequence)).unwrap();
        }
        server
    });
    let pings = thread::spawn(move || {
        for timestamp_us in 0..2000 {
            client_writer.send(&Message::Ping { timestamp_us }).unwrap();
        }
        client_writer
    });
    let reading = thread::spawn(move || {
        for timestamp_us in 0..2000 {
            assert_eq!(host_reader.recv().unwrap(), Message::Ping { timestamp_us });
        }
        host_reader
    });
    for sequence in 0..FRAMES {
        assert!(client.recv().unwrap() == big_frame(sequence), "{sequence}");
    }
    let (_server, mut client_writer) = (video.join().unwrap(), pings.join().unwrap());
    let mut host_reader = reading.join().unwrap();

    // Sin video, tras un cambio de claves que pidió el receptor, todo sigue igual.
    client.refresh_keys().unwrap();
    client_writer.send(&Message::RequestKeyframe).unwrap();
    assert_eq!(host_reader.recv().unwrap(), Message::RequestKeyframe);
    let (ping, pong) = (
        Message::Ping { timestamp_us: 1 },
        Message::Pong { timestamp_us: 1 },
    );
    host_reader.send(&ping).unwrap();
    assert_eq!(client.recv().unwrap(), ping);
    client_writer.send(&pong).unwrap();
    assert_eq!(host_reader.recv().unwrap(), pong);
}

/// Con el envío atascado porque el otro lado no lee, la lectura sigue funcionando.
#[test]
fn un_envio_atascado_no_impide_leer() {
    let (host, receiver) = (store("atasco", "host"), store("atasco", "receptor"));
    let (mut server, mut client) = connected(&host, &receiver, Purpose::Session);
    server.set_deadline(None);
    client.set_deadline(None);
    let mut reader = server.try_clone().unwrap();
    let sending =
        thread::spawn(move || (0..).find_map(|sequence| server.send(&big_frame(sequence)).err()));
    thread::sleep(Duration::from_millis(500));
    assert!(!sending.is_finished());
    client
        .send(&Message::Bye {
            reason: "fin".into(),
        })
        .unwrap();
    let start = Instant::now();
    assert_eq!(
        reader.recv().unwrap(),
        Message::Bye {
            reason: "fin".into()
        }
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    reader.close();
    assert!(sending.join().unwrap().is_some());
}
