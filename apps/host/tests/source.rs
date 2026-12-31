//! Comportamiento del host con una fuente falsa, alimentada desde otro hilo como
//! hará PipeWire en Linux. No necesita pantalla.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{
    sync::mpsc::{Receiver, Sender, channel},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use common::{connect, listen, paired};
use sharedesktop_host::{Options, Summary, serve_one};
use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_transport::{TlsTransport, Transport, TransportError, client_handshake};
use sharedesktop_video::{
    Captured, Content, Decoder, FrameSource, I420Frame, OpenH264Decoder, SourceError, Timing,
};

const MODE: DisplayMode = DisplayMode {
    width: 320,
    height: 180,
    refresh_mhz: 60_000,
};
/// Brillo que sirve de señal: el negro es 16.
const BLACK: u8 = 16;
const TIMEOUT: Duration = Duration::from_secs(5);

enum Event {
    Image(u8),
    Lost,
    Resized,
    Error(SourceError),
}

struct Fake {
    events: Receiver<Event>,
    size: (usize, usize),
    image: Option<I420Frame>,
    lost: bool,
}

impl FrameSource for Fake {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn next(&mut self, _tick: u64, timeout: Duration) -> Result<Captured, SourceError> {
        // Como una captura real, se queda con lo más nuevo que ya haya llegado.
        let mut event = self.events.recv_timeout(timeout).ok();
        while let Ok(newer) = self.events.try_recv() {
            event = Some(newer);
        }
        match event {
            Some(Event::Image(luma)) => {
                let mut image = I420Frame::new(self.size.0, self.size.1)?;
                image.clear();
                image.planes_mut().y.fill(luma);
                self.image = Some(image);
                self.lost = false;
                return Ok(Captured::New(Timing {
                    captured: Instant::now(),
                    capture: Duration::ZERO,
                    convert: Duration::ZERO,
                    waited: None,
                }));
            }
            Some(Event::Lost) => self.lost = true,
            Some(Event::Resized) => {
                self.size = (640, 360);
                return Ok(Captured::SizeChanged);
            }
            Some(Event::Error(error)) => return Err(error),
            None => {}
        }
        Ok(if self.lost {
            Captured::Unavailable
        } else {
            Captured::Unchanged
        })
    }

    fn image(&self) -> Option<&I420Frame> {
        self.image.as_ref()
    }

    fn discard(&mut self) {
        self.image = None;
    }
}

type Host = JoinHandle<Result<Summary, TransportError>>;

struct Client {
    transport: TlsTransport,
    decoder: OpenH264Decoder,
    image: I420Frame,
}

struct Seen {
    keyframe: bool,
    luma: u8,
}

/// Arranca el host y se conecta. `before` son los cambios previos a la conexión.
fn start(test: &str, before: Vec<Event>) -> (Sender<Event>, Host, Result<Client, TransportError>) {
    let (listener, addr) = listen();
    let (host_store, store) = paired(test);
    let (sender, events) = channel();
    for event in before {
        sender.send(event).unwrap();
    }
    let host = thread::spawn(move || {
        let (width, height) = (MODE.width.into(), MODE.height.into());
        let mut source = Fake {
            events,
            size: (width, height),
            // Imagen de antes de conectarse.
            image: I420Frame::new(width, height).ok(),
            lost: false,
        };
        let options = Options {
            content: Content::Screen,
            ..Options::default()
        };
        let result = serve_one(&listener, &host_store, &mut source, &options);
        assert!(source.image.is_none(), "sin receptor no se guarda nada");
        result
    });
    let mut transport = connect(addr, &store);
    let client = client_handshake(&mut transport, "prueba".into(), MODE).map(|mode| Client {
        transport,
        decoder: OpenH264Decoder::new(mode.width.into(), mode.height.into()).unwrap(),
        image: I420Frame::default(),
    });
    (sender, host, client)
}

impl Client {
    /// Siguiente cuadro, o `None` si no llega ninguno en ese tiempo.
    fn frame(&mut self, timeout: Duration) -> Option<Seen> {
        self.transport.set_deadline(Some(Instant::now() + timeout));
        loop {
            match self.transport.recv() {
                Ok(Message::VideoFrame(frame)) => {
                    self.decoder.decode(&frame.data, &mut self.image).unwrap();
                    return Some(Seen {
                        keyframe: frame.keyframe,
                        luma: self.image.planes().y[320 * 90 + 160],
                    });
                }
                Ok(Message::Ping { .. }) => {}
                Err(TransportError::Timeout) => return None,
                other => panic!("{other:?}"),
            }
        }
    }

    /// Cuadros hasta que el host deja de enviar.
    fn until_quiet(&mut self) -> Vec<Seen> {
        std::iter::from_fn(|| self.frame(Duration::from_millis(400))).collect()
    }

    fn bye(&mut self) -> String {
        self.transport.set_deadline(Some(Instant::now() + TIMEOUT));
        loop {
            match self.transport.recv().unwrap() {
                Message::Bye { reason } => return reason,
                Message::VideoFrame(_) | Message::Ping { .. } => {}
                other => panic!("{:?}", other.kind()),
            }
        }
    }

    fn request_keyframe(&mut self) {
        self.transport.set_deadline(Some(Instant::now() + TIMEOUT));
        self.transport.send(&Message::RequestKeyframe).unwrap();
    }

    fn leave(mut self) {
        let reason = "fin".into();
        self.transport.set_deadline(Some(Instant::now() + TIMEOUT));
        self.transport.send(&Message::Bye { reason }).unwrap();
    }
}

fn is(luma: u8, expected: u8) -> bool {
    luma.abs_diff(expected) <= 3
}

#[test]
fn pantalla_quieta_deja_de_enviar_y_repite_si_se_pide() {
    let (events, host, client) = start(
        "pantalla_quieta_deja_de_enviar_y_repite_si_se_pide",
        vec![Event::Image(100)],
    );
    let mut client = client.unwrap();
    let seen = client.until_quiet();
    // El cuadro clave y las repeticiones que recuperan su nitidez.
    assert_eq!(seen.len(), 16);
    assert!(seen[0].keyframe);
    assert!(seen.iter().all(|frame| is(frame.luma, 100)));

    client.request_keyframe();
    let seen = client.until_quiet();
    assert_eq!(seen.len(), 16);
    assert!(seen[0].keyframe);
    assert!(seen.iter().all(|frame| is(frame.luma, 100)));

    events.send(Event::Image(180)).unwrap();
    let frame = client.frame(TIMEOUT).unwrap();
    assert!(is(frame.luma, 180));
    client.leave();
    let summary = host.join().unwrap().unwrap();
    // La pantalla estuvo quieta unos 48 turnos, que no son omisiones. Solo pueden
    // perderse unos pocos por el primer cuadro, que tarda más con varios hilos.
    assert!(summary.omitted < 20, "{} omitidos", summary.omitted);
    assert!(summary.repeated >= 31);
}

#[test]
fn una_interrupcion_corta_no_se_nota() {
    let (events, host, client) =
        start("una_interrupcion_corta_no_se_nota", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    client.frame(TIMEOUT).unwrap();
    events.send(Event::Lost).unwrap();
    thread::sleep(Duration::from_millis(500));
    events.send(Event::Image(180)).unwrap();
    let seen = client.until_quiet();
    assert!(seen.iter().all(|frame| frame.luma > 90));
    assert!(is(seen.last().unwrap().luma, 180));
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn sin_acceso_se_envia_negro_y_no_vuelve_la_imagen_anterior() {
    let (events, host, client) = start(
        "sin_acceso_se_envia_negro_y_no_vuelve_la_imagen_anterior",
        vec![Event::Image(100)],
    );
    let mut client = client.unwrap();
    client.until_quiet();

    let lost = Instant::now();
    events.send(Event::Lost).unwrap();
    let black = client.frame(TIMEOUT).unwrap();
    let elapsed = lost.elapsed();
    assert!(black.keyframe && is(black.luma, BLACK));
    assert!(
        (Duration::from_millis(950)..Duration::from_millis(1500)).contains(&elapsed),
        "{elapsed:?}"
    );

    client.request_keyframe();
    let seen = client.until_quiet();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].keyframe && is(seen[0].luma, BLACK));

    events.send(Event::Image(180)).unwrap();
    let frame = client.frame(TIMEOUT).unwrap();
    assert!(frame.keyframe && is(frame.luma, 180));
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn conectarse_sin_acceso_recibe_negro() {
    let (events, host, client) = start("conectarse_sin_acceso_recibe_negro", vec![Event::Lost]);
    let mut client = client.unwrap();
    let seen = client.until_quiet();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].keyframe && is(seen[0].luma, BLACK));

    events.send(Event::Image(180)).unwrap();
    let frame = client.frame(TIMEOUT).unwrap();
    assert!(frame.keyframe && is(frame.luma, 180));
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn cambiar_de_tamano_termina_con_un_motivo_claro() {
    let (events, host, client) = start(
        "cambiar_de_tamano_termina_con_un_motivo_claro",
        vec![Event::Image(100)],
    );
    let mut client = client.unwrap();
    client.frame(TIMEOUT).unwrap();
    events.send(Event::Resized).unwrap();
    assert!(client.bye().contains("cambió de resolución"));
    drop(client);
    assert!(!host.join().unwrap().unwrap().source_ended);
}

#[test]
fn si_el_sistema_cierra_la_captura_termina_la_fuente() {
    let (events, host, client) = start(
        "si_el_sistema_cierra_la_captura_termina_la_fuente",
        vec![Event::Image(100)],
    );
    let mut client = client.unwrap();
    let ended = SourceError::Ended("permiso retirado".into());
    events.send(Event::Error(ended)).unwrap();
    assert!(client.bye().contains("permiso retirado"));
    drop(client);
    assert!(host.join().unwrap().unwrap().source_ended);
}

#[test]
fn una_pantalla_no_admitida_rechaza_la_conexion() {
    // Un motivo larguísimo no debe pasar el límite del protocolo.
    let error = SourceError::Unsupported("girada ".repeat(100));
    let (_events, host, client) = start(
        "una_pantalla_no_admitida_rechaza_la_conexion",
        vec![Event::Error(error)],
    );
    let Err(TransportError::Rejected(reason)) = client.map(|_| ()) else {
        panic!("debía rechazarse");
    };
    assert!(reason.contains("girada"));
    assert!(host.join().unwrap().is_err());
}
