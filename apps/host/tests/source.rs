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
use sharedesktop_host::{DEFAULT_IN_FLIGHT, Options, Summary, serve_one};
use sharedesktop_protocol::{DisplayMode, FrameDone, Message};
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
    Hidden,
    Resized,
    Error(SourceError),
}

struct Fake {
    events: Receiver<Event>,
    size: (usize, usize),
    image: Option<I420Frame>,
    lost: bool,
    hidden: Option<Instant>,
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
                self.hidden = None;
                return Ok(Captured::New(Timing {
                    captured: Instant::now(),
                    capture: Duration::ZERO,
                    convert: Duration::ZERO,
                    waited: None,
                }));
            }
            Some(Event::Lost) => self.lost = true,
            Some(Event::Hidden) => self.hidden = Some(Instant::now()),
            Some(Event::Resized) => {
                self.size = (640, 360);
                return Ok(Captured::SizeChanged);
            }
            Some(Event::Error(error)) => return Err(error),
            None => {}
        }
        Ok(if let Some(since) = self.hidden {
            Captured::Hidden(since)
        } else if self.lost {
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
    /// Confirma cada cuadro al recibirlo, como un receptor de verdad.
    confirms: bool,
    last: u64,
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
            hidden: None,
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
    let client = client_handshake(&mut transport, "prueba".into(), MODE).map(|accepted| Client {
        transport,
        decoder: OpenH264Decoder::new(accepted.mode.width.into(), accepted.mode.height.into())
            .unwrap(),
        image: I420Frame::default(),
        confirms: true,
        last: 0,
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
                    self.last = frame.sequence;
                    if self.confirms {
                        self.confirm();
                    }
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

    /// Confirma todo lo recibido.
    fn confirm(&mut self) {
        self.transport.set_deadline(Some(Instant::now() + TIMEOUT));
        let done = FrameDone {
            sequence: self.last,
            shown: false,
            receiver_us: 0,
        };
        self.transport.send(&Message::FrameDone(done)).unwrap();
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
        // Cerrar con cuadros sin leer corta la conexión y el host perdería la despedida.
        while self.transport.recv().is_ok() {}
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
    assert!(
        summary.omitted_encoding < 20,
        "{}",
        summary.omitted_encoding
    );
    assert_eq!(summary.omitted_network, 0);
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

/// Con margen para un equipo cargado, pero lejos del segundo que se espera sin aviso.
const AT_ONCE: Duration = Duration::from_millis(400);

#[test]
fn al_bloquear_la_sesion_el_negro_sale_al_momento() {
    let (events, host, client) = start("bloqueo", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    client.until_quiet();

    let locked = Instant::now();
    events.send(Event::Hidden).unwrap();
    let black = client.frame(TIMEOUT).unwrap();
    assert!(locked.elapsed() < AT_ONCE, "{:?}", locked.elapsed());
    assert!(black.keyframe && is(black.luma, BLACK), "{}", black.luma);
    assert!(client.until_quiet().is_empty());

    events.send(Event::Image(180)).unwrap();
    let frame = client.frame(TIMEOUT).unwrap();
    assert!(frame.keyframe && is(frame.luma, 180));
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn varios_bloqueos_seguidos_no_desconectan() {
    let (events, host, client) = start("varios_bloqueos", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    client.until_quiet();
    for luma in [120, 150, 180] {
        events.send(Event::Hidden).unwrap();
        let black = client.frame(TIMEOUT).unwrap();
        assert!(black.keyframe && is(black.luma, BLACK), "{}", black.luma);
        assert!(client.until_quiet().is_empty());
        events.send(Event::Image(luma)).unwrap();
        let frame = client.frame(TIMEOUT).unwrap();
        assert!(frame.keyframe && is(frame.luma, luma), "{}", frame.luma);
        client.until_quiet();
    }
    client.leave();
    assert!(!host.join().unwrap().unwrap().source_ended);
}

#[test]
fn el_negro_al_bloquear_tampoco_espera_a_la_red() {
    let (events, host, client) = start("bloqueo_con_limite", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    fill(&mut client);
    // Una imagen capturada y no enviada no debe aparecer después.
    events.send(Event::Image(180)).unwrap();
    thread::sleep(Duration::from_millis(100));
    let locked = Instant::now();
    events.send(Event::Hidden).unwrap();
    let black = client.frame(TIMEOUT).unwrap();
    assert!(locked.elapsed() < AT_ONCE, "{:?}", locked.elapsed());
    assert!(black.keyframe && is(black.luma, BLACK), "{}", black.luma);
    client.confirm();
    client.confirms = true;
    assert!(client.until_quiet().is_empty());
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn conectarse_con_la_sesion_bloqueada_recibe_negro() {
    let (events, host, client) = start("conectarse_bloqueada", vec![Event::Hidden]);
    let mut client = client.unwrap();
    let seen = client.until_quiet();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].keyframe && is(seen[0].luma, BLACK));
    events.send(Event::Image(180)).unwrap();
    assert!(is(client.frame(TIMEOUT).unwrap().luma, 180));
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
    assert!(client.bye().contains("de 320x180 a 640x360"));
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
fn si_la_captura_termina_sin_receptor_el_host_tambien() {
    struct Revoked;
    impl FrameSource for Revoked {
        fn size(&self) -> (usize, usize) {
            (MODE.width.into(), MODE.height.into())
        }
        fn next(&mut self, _: u64, _: Duration) -> Result<Captured, SourceError> {
            Ok(Captured::Unchanged)
        }
        fn image(&self) -> Option<&I420Frame> {
            None
        }
        fn discard(&mut self) {}
        fn ended(&mut self) -> Option<SourceError> {
            Some(SourceError::Ended("permiso retirado".into()))
        }
    }
    let (listener, _) = listen();
    let (store, _) = paired("termina_sin_receptor");
    let error = serve_one(&listener, &store, &mut Revoked, &Options::default()).unwrap_err();
    assert!(error.to_string().contains("permiso retirado"));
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

/// Deja de confirmar y espera a que el host llegue al límite.
fn fill(client: &mut Client) {
    client.confirms = false;
    let sent = client.until_quiet().len();
    // Con el equipo cargado puede cumplirse antes el límite de tiempo.
    assert!((1..=DEFAULT_IN_FLIGHT).contains(&sent), "{sent}");
}

#[test]
fn con_el_limite_lleno_no_codifica_y_al_confirmar_envia_lo_mas_nuevo() {
    let (events, host, client) = start("limite_lleno", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    fill(&mut client);
    // Varias imágenes que nadie llega a ver.
    for luma in [120, 140, 160, 180] {
        events.send(Event::Image(luma)).unwrap();
        thread::sleep(Duration::from_millis(60));
    }
    assert!(client.frame(Duration::from_millis(200)).is_none());

    let start = Instant::now();
    client.confirm();
    client.confirms = true;
    let frame = client.frame(TIMEOUT).unwrap();
    // No espera al siguiente sondeo de la pantalla ni pasa por las intermedias.
    assert!(start.elapsed() < Duration::from_millis(45), "{start:?}");
    assert!(is(frame.luma, 180), "{}", frame.luma);
    client.leave();
    let summary = host.join().unwrap().unwrap();
    assert!(summary.omitted_network > 10, "{}", summary.omitted_network);
}

#[test]
fn un_error_de_decodificacion_con_el_limite_lleno_no_para_el_video() {
    let (_events, host, client) = start("clave_con_limite", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    fill(&mut client);
    client.request_keyframe();
    let seen = client.until_quiet();
    // Solo pasa el cuadro clave.
    assert_eq!(seen.len(), 1);
    assert!(seen[0].keyframe);
    client.confirm();
    client.confirms = true;
    assert!(client.frame(TIMEOUT).is_some());
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn el_negro_por_bloqueo_no_espera_a_la_red() {
    let (events, host, client) = start("negro_con_limite", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    fill(&mut client);
    let lost = Instant::now();
    // Una imagen capturada y no enviada tampoco debe aparecer después.
    events.send(Event::Image(180)).unwrap();
    thread::sleep(Duration::from_millis(100));
    events.send(Event::Lost).unwrap();
    let black = client.frame(TIMEOUT).unwrap();
    assert!(black.keyframe && is(black.luma, BLACK), "{}", black.luma);
    assert!(lost.elapsed() < Duration::from_millis(1600));
    client.confirm();
    client.confirms = true;
    assert!(client.until_quiet().is_empty());
    client.leave();
    host.join().unwrap().unwrap();
}

#[test]
fn recuperar_la_pantalla_con_el_limite_lleno_no_acaba_en_negro() {
    let (events, host, client) = start("recuperar_con_limite", vec![Event::Image(100)]);
    let mut client = client.unwrap();
    fill(&mut client);
    events.send(Event::Lost).unwrap();
    thread::sleep(Duration::from_millis(300));
    events.send(Event::Image(180)).unwrap();
    assert!(client.frame(Duration::from_millis(1300)).is_none());
    client.confirm();
    client.confirms = true;
    assert!(is(client.frame(TIMEOUT).unwrap().luma, 180));
    client.leave();
    host.join().unwrap().unwrap();
}
