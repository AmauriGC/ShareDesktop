// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use sharedesktop_security::{
    ATTEMPTS, CODE_LIFETIME, Code, Confirmation, Exchange, Fingerprint, Offer, PairingContext,
    Side, Store,
};

fn identity(name: &str) -> Fingerprint {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("emparejar-{name}"));
    Store::open(dir).unwrap().identity().fingerprint()
}

fn context(host: &str, receiver: &str, channel: u8) -> PairingContext {
    PairingContext {
        host: identity(host),
        receiver: identity(receiver),
        channel: [channel; 32],
    }
}

fn code(text: &str) -> Code {
    Code::parse(text).unwrap()
}

/// Hace el intercambio con lo que ve cada lado.
fn exchange(
    host: (&str, PairingContext),
    receiver: (&str, PairingContext),
) -> (Confirmation, Confirmation) {
    let (host, from_host) = Exchange::start(Side::Host, &code(host.0), host.1);
    let (receiver, from_receiver) = Exchange::start(Side::Receiver, &code(receiver.0), receiver.1);
    (
        host.finish(&from_receiver).unwrap(),
        receiver.finish(&from_host).unwrap(),
    )
}

fn agree((host, receiver): (Confirmation, Confirmation)) -> bool {
    let pair = (host.verify(&receiver.ours()), receiver.verify(&host.ours()));
    assert_eq!(pair.0, pair.1);
    pair.0
}

#[test]
fn solo_coinciden_con_el_mismo_codigo_identidades_y_conexion() {
    let good = context("a", "b", 1);
    assert!(agree(exchange(("012345", good), ("012345", good))));
    assert!(!agree(exchange(("012345", good), ("012346", good))));
    for seen_by_receiver in [
        context("c", "b", 1),
        context("a", "c", 1),
        context("a", "b", 2),
        context("b", "a", 1),
    ] {
        assert!(!agree(exchange(
            ("012345", good),
            ("012345", seen_by_receiver)
        )));
    }
}

#[test]
fn devolver_la_confirmacion_o_el_mensaje_propio_no_sirve() {
    let good = context("a", "b", 1);
    let (host, receiver) = exchange(("012345", good), ("012345", good));
    assert!(!receiver.verify(&receiver.ours()));
    assert!(!host.verify(&host.ours()));

    let (exchange, own) = Exchange::start(Side::Host, &code("012345"), good);
    assert!(exchange.finish(&own).is_err());
    for bad in [&[][..], &[0x41], &[0x41; 33], &[0xff; 64]] {
        let (exchange, _) = Exchange::start(Side::Host, &code("012345"), good);
        // Un punto que casualmente sea válido tampoco confirma nada.
        if let Ok(confirmation) = exchange.finish(bad) {
            assert!(!confirmation.verify(&[0; 32]));
        }
    }
}

#[test]
fn cada_intento_gasta_aunque_se_abandone() {
    let now = Instant::now();
    let mut offer = Offer::new(code("123456"), now);
    for left in (0..ATTEMPTS).rev() {
        assert!(offer.begin_attempt(now).is_some());
        assert_eq!(offer.attempts_left(), left);
    }
    assert!(offer.begin_attempt(now).is_none());
}

#[test]
fn el_ultimo_intento_puede_acertar() {
    let now = Instant::now();
    let mut offer = Offer::new(code("123456"), now);
    for _ in 0..ATTEMPTS {
        offer.begin_attempt(now).unwrap();
    }
    assert!(offer.complete(now));
}

#[test]
fn el_codigo_caduca_y_vale_una_vez() {
    let now = Instant::now();
    let just_before = now + CODE_LIFETIME - Duration::from_millis(1);
    let mut offer = Offer::new(code("123456"), now);
    assert!(offer.begin_attempt(just_before).is_some());
    assert!(offer.begin_attempt(now + CODE_LIFETIME).is_none());

    // Empezar a tiempo y terminar tarde tampoco vale.
    let mut offer = Offer::new(code("123456"), now);
    offer.begin_attempt(now).unwrap();
    assert!(!offer.complete(now + CODE_LIFETIME));

    // Dos equipos a la vez con el código correcto: solo entra uno.
    let mut offer = Offer::new(code("123456"), now);
    offer.begin_attempt(now).unwrap();
    offer.begin_attempt(now).unwrap();
    assert!(offer.complete(now));
    assert!(!offer.complete(now));
    assert!(offer.begin_attempt(now).is_none());
}

#[test]
fn formato_del_codigo() {
    for _ in 0..200 {
        let code = Code::generate().unwrap();
        assert_eq!(code.reveal().len(), 6);
        assert!(Code::parse(code.reveal()).is_ok());
    }
    assert_eq!(code(" 012 345\r\n").reveal(), "012345");
    assert_eq!(code("012-345").reveal(), "012345");
    for bad in ["", "12345", "1234567", "12345a", "１２３４５６"] {
        assert!(Code::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn el_codigo_no_aparece_en_depuracion() {
    let code = code("918273");
    let offer = Offer::new(code.clone(), Instant::now());
    let text = format!(
        "{code:?} {offer:?} {:?}",
        Code::parse("9182733").unwrap_err()
    );
    assert!(!text.contains("9182"), "{text}");
}
