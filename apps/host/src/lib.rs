//! Lógica del equipo principal: atiende a un receptor y le envía cuadros.

mod accept;
mod desk;
mod encoder;
mod flow;
mod keyframes;
mod network;
mod pacer;
mod pairing;
mod pattern;
mod platform;
mod pulse;
mod quality;
mod stages;
mod stream;

use std::{
    net::TcpListener,
    time::{Duration, Instant},
};

use sharedesktop_control::{self as control, Controls, Event, Reporter};
use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_security::{Permission, Store};
use sharedesktop_transport::{Accepted, Connection, Notice, TransportError, send_welcome};
use sharedesktop_video::{Access, Captured, Content, FrameSource, SourceError};

use desk::{Desk, Visitor};
use keyframes::FrameWeights;
use stages::Stages;
use stream::{End, Guard, Prepared, Stream};

pub use encoder::{Codec, Hardware, HardwareFactory};
pub use network::{Listen, Reach, choose_address};
pub use pairing::pair;
pub use pattern::Pattern;
pub use platform::{Memory, hardware_encoder, local_network, screen_capture};
pub use quality::{hz_help, is_valid_hz, is_valid_mbps, mbps_help};

const STOPPED: &str = "el host dejó de compartir";
const MAX_REFRESH_MHZ: u32 = 60_000;
/// Letras de un motivo de cierre. El protocolo admite 256 bytes.
const MAX_REASON_CHARS: usize = 120;

/// Cuadros sin confirmar que admite la red antes de omitir.
pub const DEFAULT_IN_FLIGHT: usize = 6;
/// Lo que se tarda como mucho en atender una orden sin receptor conectado.
const ORDER_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct Options {
    /// Tipo de imagen para el que se ajusta el códec.
    pub content: Content,
    /// Cuadros que se envían antes de despedirse. Sin valor, no hay límite.
    pub max_frames: Option<u64>,
    /// Cuadros enviados sin confirmar a partir de los que se deja de codificar.
    pub max_in_flight: usize,
    /// Muestra los mensajes internos del códec.
    pub diagnostics: bool,
    /// Sin valor, los elige el códec según el tamaño.
    pub mbps: Option<u32>,
    /// Sin valor, la del receptor.
    pub hz: Option<u32>,
    /// Adónde van los mensajes.
    pub reporter: Reporter,
    /// Órdenes de quien controla el programa.
    pub controls: Controls,
    pub codec: Codec,
    /// Cómo se crea el codificador por GPU. Las pruebas ponen aquí uno falso.
    pub hardware: HardwareFactory,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            content: Content::default(),
            max_frames: None,
            max_in_flight: DEFAULT_IN_FLIGHT,
            diagnostics: false,
            mbps: None,
            hz: None,
            reporter: Reporter::default(),
            controls: Controls::default(),
            codec: Codec::default(),
            hardware: hardware_encoder,
        }
    }
}

#[derive(Debug)]
pub struct Summary {
    pub frames: u64,
    /// Turnos perdidos porque el host tardó en capturar, convertir o codificar.
    pub omitted_encoding: u64,
    /// Turnos con imagen nueva perdidos porque la red no admitía más cuadros.
    pub omitted_network: u64,
    /// Imágenes que el codificador decidió no enviar.
    pub skipped: u64,
    /// Cuadros enviados sin que la pantalla cambiara.
    pub repeated: u64,
    /// Imágenes que entregó el sistema durante la sesión, si se sabe.
    pub delivered: Option<u64>,
    pub weights: FrameWeights,
    pub stages: Stages,
    /// Qué codificador se usó.
    pub encoder: String,
    pub reason: String,
    /// La fuente terminó y no sirve para más sesiones.
    pub source_ended: bool,
}

/// Atiende a los equipos emparejados, de uno en uno, hasta que termine la fuente o
/// pidan parar.
pub fn serve(
    listener: &TcpListener,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<(), TransportError> {
    // La calidad que se cambie en una sesión vale para las siguientes.
    let mut options = options.clone();
    let reporter = options.reporter.clone();
    let desk = Desk::open(listener, store, &reporter)?;
    while let Some(visitor) = next_visitor(&desk, source, &mut options)? {
        match serve_visitor(&desk, visitor, store, source, &mut options) {
            Ok(summary) => {
                reporter.console(&format!(
                    "Sesión terminada: {:?}\n{}cuadros {} | repetidos {} | omitidos por codificar {} | omitidos por la red {} | sin codificar {}\ncodificador: {}\n{}{}",
                    summary.reason,
                    summary
                        .delivered
                        .map_or_else(String::new, |count| format!("imágenes del sistema {count} | ")),
                    summary.frames,
                    summary.repeated,
                    summary.omitted_encoding,
                    summary.omitted_network,
                    summary.skipped,
                    summary.encoder,
                    summary.weights,
                    summary.stages
                ));
                // El motivo saldrá como error, porque el host termina. Una vez basta.
                if summary.source_ended {
                    return Err(TransportError::Internal(summary.reason));
                }
                reporter.event(Event::Disconnected {
                    motivo: summary.reason.clone(),
                });
            }
            Err(error) => {
                if !reporter.is_control() {
                    reporter.warn(&format!("Sesión interrumpida: {error}"));
                }
                reporter.event(Event::Disconnected {
                    motivo: error.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Espera al siguiente receptor atendiendo las órdenes. `None` si piden parar.
fn next_visitor(
    desk: &Desk,
    source: &mut dyn FrameSource,
    options: &mut Options,
) -> Result<Option<Visitor>, TransportError> {
    while !options.controls.is_stopped() {
        // Sin esto, retirar el permiso no se notaría hasta la siguiente conexión.
        if let Some(error) = source.ended() {
            return Err(TransportError::Internal(short(&error)));
        }
        tell_access(source, &options.reporter);
        if let Some(change) = options.controls.take_quality() {
            let rejected = quality::apply(options, change);
            options.reporter.event(Event::Quality {
                mbps: options.mbps,
                hz: options.hz,
                sin_aplicar: rejected,
            });
        }
        if let Some(visitor) = desk.next(ORDER_INTERVAL) {
            return Ok(Some(visitor));
        }
    }
    Ok(None)
}

/// Cuenta si cambió el acceso a la pantalla. Con receptor o sin él.
fn tell_access(source: &mut dyn FrameSource, reporter: &Reporter) {
    let Some(access) = source.access_changed() else {
        return;
    };
    let (estado, text) = match access {
        Access::Open => (
            control::Access::Open,
            "Se vuelve a compartir la pantalla".to_string(),
        ),
        Access::Locked { lag } => {
            let lag = lag.map_or_else(String::new, |lag| {
                format!(
                    " El aviso llegó {} ms después de que el sistema cortara la captura",
                    lag.as_millis()
                )
            });
            let text = format!("Sesión bloqueada: no se muestra la pantalla.{lag}");
            (control::Access::Locked, text)
        }
        Access::Asking => (
            control::Access::Asking,
            "El sistema pregunta otra vez qué pantalla compartir: elígela en su diálogo".into(),
        ),
    };
    reporter.console(&text);
    reporter.event(Event::Access { estado });
}

/// Atiende a un solo receptor.
pub fn serve_one(
    listener: &TcpListener,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    let mut options = options.clone();
    let desk = Desk::open(listener, store, &options.reporter)?;
    let Some(visitor) = next_visitor(&desk, source, &mut options)? else {
        return Err(TransportError::Internal(STOPPED.into()));
    };
    serve_visitor(&desk, visitor, store, source, &mut options)
}

fn serve_visitor(
    desk: &Desk,
    visitor: Visitor,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &mut Options,
) -> Result<Summary, TransportError> {
    let id = visitor.id;
    let result = serve_session(visitor, store, source, options);
    // Sin receptor no se conserva ninguna imagen de la pantalla.
    source.discard();
    desk.finish(id);
    result
}

fn serve_session(
    visitor: Visitor,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &mut Options,
) -> Result<Summary, TransportError> {
    let mut transport = visitor.transport;
    let mut prepared = Prepared {
        image: None,
        unavailable: false,
    };
    let screen = visitor.hello.mode;
    source.fit((screen.width.into(), screen.height.into()));
    let limit_mhz = visitor.hello.mode.refresh_mhz.min(MAX_REFRESH_MHZ);
    // El host decide la resolución, salvo en una pantalla nueva, y respeta la frecuencia.
    let mode = match prepare(source)
        .map_err(|error| short(&error))
        .and_then(|ready| {
            prepared = ready;
            choose_mode(source.size(), refresh_mhz(limit_mhz, options.hz))
        }) {
        Ok(mode) => mode,
        Err(reason) => {
            transport.reject(&reason);
            return Err(TransportError::Internal(reason));
        }
    };
    let accepted = Accepted {
        mode,
        is_test_image: source.is_test_image(),
    };
    send_welcome(&mut transport, accepted)?;
    options.reporter.console(&format!(
        "Compartiendo con {:?}: {}x{} a {} mHz",
        visitor.name, mode.width, mode.height, mode.refresh_mhz
    ));
    options.reporter.event(Event::Connected {
        nombre: visitor.name.clone(),
        huella: transport.peer().to_hex(),
        ancho: mode.width.into(),
        alto: mode.height.into(),
        hz: mode.refresh_mhz / 1000,
    });
    let size = source.size();
    let max_frames = options.max_frames;
    let delivered = source.delivered();
    let mut stream = Stream::new(source, &prepared, mode, limit_mhz, options)
        .map_err(|error| TransportError::Internal(error.to_string()))?;
    let peer = transport.peer();
    let mut connection = Connection::start(Box::new(transport), |message| match message {
        Message::RequestKeyframe => Ok(Some(Notice::Keyframe)),
        Message::FrameDone(done) => Ok(Some(Notice::FrameDone(done, Instant::now()))),
        other => Err(TransportError::Unexpected(other.kind())),
    })?;

    let guard = Guard {
        replaced: &visitor.replaced,
        is_paired: &|| {
            store
                .find(peer, Permission::CanViewUs)
                .map(|peer| peer.is_some())
        },
    };
    let mut source_ended = false;
    let reason = match stream.run(&mut connection, max_frames, &guard) {
        Ok(End::Peer(reason)) => reason,
        Ok(End::Replaced) => "el mismo equipo abrió otra conexión".into(),
        Ok(End::Forgotten) => {
            let reason = "este equipo dejó de estar emparejado con el host";
            // Si ya no responde, el resultado es el mismo: deja de ver la pantalla.
            let _ = connection.finish(reason);
            reason.into()
        }
        Ok(End::Stopped) => {
            // Si ya no responde, el resultado es el mismo: deja de ver la pantalla.
            let _ = connection.finish(STOPPED);
            STOPPED.into()
        }
        Ok(End::Limit) => {
            connection.finish("fin de la transmisión")?;
            "límite de cuadros".into()
        }
        Ok(End::Resized) => {
            let now = stream.size();
            let reason = format!(
                "la pantalla compartida cambió de tamaño, de {}x{} a {}x{}; vuelve a conectarte",
                size.0, size.1, now.0, now.1
            );
            connection.finish(&reason)?;
            reason
        }
        Ok(End::Source(error)) => {
            source_ended = matches!(error, SourceError::Ended(_) | SourceError::Denied);
            let reason = short(&error);
            // Si el receptor ya no está, importa más el motivo original.
            let _ = connection.finish(&reason);
            reason
        }
        Err(error) => connection.settle(error)?,
    };
    let delivered = stream
        .delivered()
        .zip(delivered)
        .map(|(now, before)| now.saturating_sub(before));
    Ok(Summary {
        delivered,
        frames: stream.sequence,
        omitted_encoding: stream.omitted_encoding(),
        omitted_network: stream.omitted_network,
        skipped: stream.skipped,
        repeated: stream.repeated,
        weights: stream.weights,
        encoder: stream.encoder.description().to_string(),
        stages: stream.stages,
        reason,
        source_ended,
    })
}

fn choose_mode(size: (usize, usize), refresh_mhz: u32) -> Result<DisplayMode, String> {
    let side = |side| u16::try_from(side).map_err(|_| "pantalla demasiado grande".to_string());
    Ok(DisplayMode {
        width: side(size.0)?,
        height: side(size.1)?,
        refresh_mhz,
    })
}

/// La pedida, sin pasar de lo que admite el receptor.
fn refresh_mhz(limit_mhz: u32, hz: Option<u32>) -> u32 {
    hz.map_or(limit_mhz, |hz| limit_mhz.min(hz.saturating_mul(1000)))
}

/// Pone al día la fuente, que pudo cambiar desde la última sesión.
fn prepare(source: &mut dyn FrameSource) -> Result<Prepared, SourceError> {
    let captured = source.next(0, Duration::ZERO)?;
    let unavailable = matches!(captured, Captured::Unavailable | Captured::Hidden(_));
    if unavailable {
        source.discard();
    }
    Ok(Prepared {
        unavailable,
        image: match captured {
            Captured::New(timing) => Some(timing),
            _ => None,
        },
    })
}

fn short(error: &SourceError) -> String {
    error.to_string().chars().take(MAX_REASON_CHARS).collect()
}
