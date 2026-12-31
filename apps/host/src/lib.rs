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
mod stages;
mod stream;

use std::{
    net::TcpListener,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_security::{Permission, Store};
use sharedesktop_transport::{Connection, Notice, TransportError, send_welcome};
use sharedesktop_video::{Captured, Content, FrameSource, SourceError};

use desk::{Desk, Visitor};
use keyframes::FrameWeights;
use stages::Stages;
use stream::{End, Guard, Prepared, Stream};

pub use encoder::{Codec, Hardware, HardwareFactory};
pub use network::{Listen, Reach, choose_address};
pub use pairing::pair;
pub use pattern::Pattern;
pub use platform::{hardware_encoder, local_network, screen_capture};

const MAX_REFRESH_MHZ: u32 = 60_000;
/// Letras de un motivo de cierre. El protocolo admite 256 bytes.
const MAX_REASON_CHARS: usize = 120;

/// Cuadros sin confirmar que admite la red antes de omitir.
pub const DEFAULT_IN_FLIGHT: usize = 6;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Tipo de imagen para el que se ajusta el códec.
    pub content: Content,
    /// Cuadros que se envían antes de despedirse. Sin valor, no hay límite.
    pub max_frames: Option<u64>,
    /// Cuadros enviados sin confirmar a partir de los que se deja de codificar.
    pub max_in_flight: usize,
    /// Muestra los mensajes internos del códec.
    pub diagnostics: bool,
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
    pub weights: FrameWeights,
    pub stages: Stages,
    /// Qué codificador se usó.
    pub encoder: String,
    pub reason: String,
    /// La fuente terminó y no sirve para más sesiones.
    pub source_ended: bool,
}

/// Atiende a los equipos emparejados, de uno en uno, hasta que termine la fuente.
pub fn serve(
    listener: &TcpListener,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<(), TransportError> {
    let desk = Desk::open(listener, store)?;
    loop {
        match serve_next(&desk, store, source, options) {
            Ok(summary) => {
                println!(
                    "Sesión terminada: {:?}\ncuadros {} | repetidos {} | omitidos por codificar {} | omitidos por la red {} | sin codificar {}\ncodificador: {}\n{}{}",
                    summary.reason,
                    summary.frames,
                    summary.repeated,
                    summary.omitted_encoding,
                    summary.omitted_network,
                    summary.skipped,
                    summary.encoder,
                    summary.weights,
                    summary.stages
                );
                if summary.source_ended {
                    return Err(TransportError::Internal(summary.reason));
                }
            }
            Err(error) => eprintln!("Sesión interrumpida: {error}"),
        }
    }
}

/// Atiende a un solo receptor.
pub fn serve_one(
    listener: &TcpListener,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    serve_next(&Desk::open(listener, store)?, store, source, options)
}

fn serve_next(
    desk: &Desk,
    store: &Store,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    let visitor = desk.next();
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
    options: &Options,
) -> Result<Summary, TransportError> {
    let mut transport = visitor.transport;
    let mut prepared = Prepared {
        image: None,
        unavailable: false,
    };
    // El host decide la resolución y respeta la frecuencia del receptor.
    let mode = match prepare(source)
        .map_err(|error| short(&error))
        .and_then(|ready| {
            prepared = ready;
            choose_mode(source.size(), visitor.hello.mode.refresh_mhz)
        }) {
        Ok(mode) => mode,
        Err(reason) => {
            transport.reject(&reason);
            return Err(TransportError::Internal(reason));
        }
    };
    send_welcome(&mut transport, mode)?;
    println!(
        "Compartiendo con {:?}: {}x{} a {} mHz",
        visitor.name, mode.width, mode.height, mode.refresh_mhz
    );
    let mut stream = Stream::new(source, &prepared, mode, options)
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
    let reason = match stream.run(&mut connection, options.max_frames, &guard) {
        Ok(End::Peer(reason)) => reason,
        Ok(End::Replaced) => "el mismo equipo abrió otra conexión".into(),
        Ok(End::Forgotten) => {
            let reason = "este equipo dejó de estar emparejado con el host";
            // Si ya no responde, el resultado es el mismo: deja de ver la pantalla.
            let _ = connection.finish(reason);
            reason.into()
        }
        Ok(End::Limit) => {
            connection.finish("fin de la transmisión")?;
            "límite de cuadros".into()
        }
        Ok(End::Resized) => {
            let reason = "la pantalla cambió de resolución; vuelve a conectarte";
            connection.finish(reason)?;
            reason.into()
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
    Ok(Summary {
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
        refresh_mhz: refresh_mhz.min(MAX_REFRESH_MHZ),
    })
}

/// Pone al día la fuente, que pudo cambiar desde la última sesión.
fn prepare(source: &mut dyn FrameSource) -> Result<Prepared, SourceError> {
    let captured = source.next(0, Duration::ZERO)?;
    if matches!(captured, Captured::Unavailable) {
        source.discard();
    }
    Ok(Prepared {
        unavailable: matches!(captured, Captured::Unavailable),
        image: match captured {
            Captured::New(timing) => Some(timing),
            _ => None,
        },
    })
}

fn short(error: &SourceError) -> String {
    error.to_string().chars().take(MAX_REASON_CHARS).collect()
}
