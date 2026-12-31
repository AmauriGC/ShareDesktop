//! Quién puede conectarse y qué pasa cuando no se debe.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

use common::{connect, listen, paired, store, trust};
use sharedesktop_host::{
    Options as HostOptions, Pattern, pair as wait_for_receiver, serve, serve_one,
};
use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_receiver::{Options as ReceiverOptions, pair, run};
use sharedesktop_security::{Code, Permission, Store};
use sharedesktop_transport::{
    PairingError, TlsTransport, Transport, TransportError, client_handshake,
};

const MODE: DisplayMode = DisplayMode {
    width: 320,
    height: 180,
    refresh_mhz: 60_000,
};

/// Host que atiende sin parar. El hilo termina con el proceso de pruebas.
fn start_host(store: &Store) -> SocketAddr {
    let (listener, addr) = listen();
    let store = store.clone();
    thread::spawn(move || {
        let mut pattern = Pattern::new(320, 180).unwrap();
        serve(&listener, &store, &mut pattern, &HostOptions::default())
    });
    addr
}

fn short() -> ReceiverOptions {
    ReceiverOptions {
        duration: Some(Duration::from_millis(300)),
        ..ReceiverOptions::default()
    }
}

/// Saluda y recibe un cuadro.
fn watch(addr: SocketAddr, store: &Store) -> Result<TlsTransport, TransportError> {
    let mut transport = connect(addr, store);
    client_handshake(&mut transport, "prueba".into(), MODE)?;
    loop {
        if let Message::VideoFrame(_) = transport.recv()? {
            return Ok(transport);
        }
    }
}

fn rejection<T>(result: Result<T, TransportError>) -> String {
    match result {
        Err(TransportError::Rejected(reason)) => reason,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("se aceptó"),
    }
}

#[test]
fn un_equipo_desconocido_u_olvidado_no_ve_nada() {
    let (host, friend) = paired("desconocido");
    let addr = start_host(&host);
    let stranger = store("desconocido", "extraño");
    assert!(rejection(watch(addr, &stranger)).contains("no está emparejado"));

    // Que el host pueda ver la pantalla de otro no le da permiso a ese otro.
    let seen = store("desconocido", "visto");
    trust(&seen, &host, None);
    assert!(rejection(watch(addr, &seen)).contains("no está emparejado"));

    run(addr, &friend, &short()).unwrap();
    // Surte efecto con el host ya abierto.
    let fingerprint = friend.identity().fingerprint().to_string();
    host.forget(&fingerprint).unwrap();
    assert!(rejection(watch(addr, &friend)).contains("no está emparejado"));
}

#[test]
fn olvidar_un_equipo_conectado_corta_su_sesion() {
    let (host, friend) = paired("olvidado-conectado");
    let addr = start_host(&host);
    let watching = {
        let friend = friend.clone();
        thread::spawn(move || run(addr, &friend, &ReceiverOptions::default()))
    };
    thread::sleep(Duration::from_millis(1500));
    assert!(!watching.is_finished());
    let start = Instant::now();
    host.forget(&friend.identity().fingerprint().to_string())
        .unwrap();
    let received = watching.join().unwrap().unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(received.reason.contains("dejó de estar emparejado"));
    assert!(rejection(watch(addr, &friend)).contains("no está emparejado"));
}

#[test]
fn quien_no_esta_autorizado_solo_recibe_el_rechazo() {
    let host = store("solo-rechazo", "host");
    let addr = start_host(&host);
    let mut transport = connect(addr, &store("solo-rechazo", "extraño"));
    assert!(matches!(transport.recv(), Ok(Message::Reject { .. })));
    assert!(matches!(transport.recv(), Err(TransportError::Closed)));
}

#[test]
fn el_receptor_no_acepta_otro_host_en_la_misma_direccion() {
    let (listener, addr) = listen();
    let (host, impostor) = (store("impostor", "host"), store("impostor", "otro"));
    let receiver = store("impostor", "receptor");
    // Un host sin emparejar.
    let error = {
        let (host, listener) = (host.clone(), listener.try_clone().unwrap());
        thread::spawn(move || {
            let mut pattern = Pattern::new(320, 180).unwrap();
            serve(&listener, &host, &mut pattern, &HostOptions::default())
        });
        run(addr, &receiver, &short()).unwrap_err().to_string()
    };
    assert!(error.contains("no está emparejado"), "{error}");

    // En la dirección del conocido responde ahora otro equipo.
    trust(&impostor, &receiver, Some(addr));
    let error = run(addr, &receiver, &short()).unwrap_err().to_string();
    assert!(error.starts_with("ATENCIÓN"), "{error}");
    assert!(error.contains("otra identidad"), "{error}");
}

#[test]
fn clientes_mudos_no_cierran_la_puerta() {
    let (host, friend) = paired("mudos");
    let addr = start_host(&host);
    let silent: Vec<_> = (0..20).map(|_| TcpStream::connect(addr).unwrap()).collect();
    let start = Instant::now();
    run(addr, &friend, &short()).unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
    drop(silent);
}

#[test]
fn uno_a_la_vez_salvo_que_vuelva_el_mismo() {
    let (host, first) = paired("ocupado");
    let second = store("ocupado", "segundo");
    trust(&host, &second, None);
    let addr = start_host(&host);

    let mut old = watch(addr, &first).unwrap();
    assert!(rejection(watch(addr, &second)).contains("otro equipo"));
    // El primero sigue recibiendo.
    old.recv().unwrap();

    // Vuelve el mismo, como tras perder el Wi-Fi: reemplaza su sesión.
    let start = Instant::now();
    let mut new = watch(addr, &first).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    while old.recv().is_ok() {}
    new.recv().unwrap();
    drop(new);

    // Al irse, el puesto queda libre.
    let deadline = Instant::now() + Duration::from_secs(5);
    while let Err(error) = watch(addr, &second) {
        assert!(rejection::<()>(Err(error)).contains("otro equipo"));
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn emparejar_y_conectarse_sin_volver_a_pedir_el_codigo() {
    let (host, receiver) = (store("completo", "host"), store("completo", "receptor"));
    let (listener, addr) = listen();
    let (sender, codes) = channel();
    let hosting = {
        let host = host.clone();
        thread::spawn(move || {
            let name = wait_for_receiver(
                &listener,
                &host,
                "el host",
                &HostOptions::default(),
                |code| {
                    sender.send(code.clone()).unwrap();
                },
            );
            let mut pattern = Pattern::new(320, 180).unwrap();
            let summary = serve_one(&listener, &host, &mut pattern, &HostOptions::default());
            (name, summary)
        })
    };
    let code = codes.recv().unwrap();
    // Mientras se empareja no se comparte nada.
    let error = run(addr, &receiver, &short()).unwrap_err();
    assert!(
        matches!(error, TransportError::PurposeMismatch),
        "{error:?}"
    );

    let last = char::from(code.reveal().as_bytes()[5] ^ 1);
    let wrong = Code::parse(&format!("{}{last}", &code.reveal()[..5])).unwrap();
    let error = pair(addr, &receiver, &wrong, "el receptor").unwrap_err();
    assert!(matches!(error, PairingError::WrongCode), "{error:?}");
    assert_eq!(
        pair(addr, &receiver, &code, "el receptor").unwrap(),
        "el host"
    );

    // El host tarda un instante en pasar de emparejar a compartir.
    let deadline = Instant::now() + Duration::from_secs(2);
    let received = loop {
        match run(addr, &receiver, &short()) {
            Ok(received) => break received,
            Err(error) => assert!(Instant::now() < deadline, "{error:?}"),
        }
    };
    assert!(received.counters.frames > 0);
    let (name, summary) = hosting.join().unwrap();
    assert_eq!(name.unwrap(), "el receptor");
    assert_eq!(summary.unwrap().reason, "el receptor terminó");
}

#[test]
fn tres_fallos_terminan_el_emparejamiento() {
    let (host, receiver) = (store("tres", "host"), store("tres", "receptor"));
    let (listener, addr) = listen();
    let (sender, codes) = channel();
    let waiting = {
        let host = host.clone();
        thread::spawn(move || {
            wait_for_receiver(
                &listener,
                &host,
                "el host",
                &HostOptions::default(),
                |code| {
                    sender.send(code.clone()).unwrap();
                },
            )
        })
    };
    let code = codes.recv().unwrap();
    let wrong = if code.reveal() == "000000" {
        "000001"
    } else {
        "000000"
    };
    let wrong = Code::parse(wrong).unwrap();
    for _ in 0..3 {
        assert!(pair(addr, &receiver, &wrong, "x").is_err());
    }
    let start = Instant::now();
    assert!(matches!(
        waiting.join().unwrap(),
        Err(PairingError::Expired)
    ));
    assert!(start.elapsed() < Duration::from_secs(2));
    let peer = receiver.identity().fingerprint();
    assert!(host.find(peer, Permission::CanViewUs).unwrap().is_none());
}

/// Reenvía entre los dos hasta que `cut` es verdadero. Entonces deja de pasar datos
/// sin cerrar nada, como cuando se va el Wi-Fi.
fn cuttable_proxy(target: SocketAddr, cut: &Arc<AtomicBool>) -> SocketAddr {
    let (listener, addr) = listen();
    let cut = Arc::clone(cut);
    thread::spawn(move || {
        let client = listener.accept().unwrap().0;
        let server = TcpStream::connect(target).unwrap();
        let pump = |mut from: TcpStream, mut to: TcpStream| {
            let cut = Arc::clone(&cut);
            thread::spawn(move || {
                let mut buf = [0; 16 * 1024];
                while let Ok(read) = from.read(&mut buf) {
                    while cut.load(Ordering::SeqCst) {
                        thread::sleep(Duration::from_millis(50));
                    }
                    if read == 0 || to.write_all(&buf[..read]).is_err() {
                        break;
                    }
                }
            })
        };
        let back = pump(server.try_clone().unwrap(), client.try_clone().unwrap());
        pump(client, server).join().unwrap();
        back.join().unwrap();
    });
    addr
}

#[test]
fn perder_la_red_avisa_en_los_dos_lados() {
    let (host, receiver) = paired("sin-red");
    let (listener, addr) = listen();
    let cut = Arc::new(AtomicBool::new(false));
    let proxy = cuttable_proxy(addr, &cut);
    let hosting = thread::spawn(move || {
        let mut pattern = Pattern::new(320, 180).unwrap();
        serve_one(&listener, &host, &mut pattern, &HostOptions::default())
    });
    let watching = thread::spawn(move || run(proxy, &receiver, &ReceiverOptions::default()));
    thread::sleep(Duration::from_millis(700));
    assert!(!hosting.is_finished() && !watching.is_finished());
    cut.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let at_receiver = watching.join().unwrap().unwrap_err();
    let at_host = hosting.join().unwrap().unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(8));
    for error in [at_host, at_receiver] {
        assert!(matches!(error, TransportError::Timeout), "{error:?}");
    }
}
