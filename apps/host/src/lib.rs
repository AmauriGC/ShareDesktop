//! Lógica del equipo principal: atiende a un receptor y le envía cuadros.

mod accept;
mod desk;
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
use sharedesktop_security::Store;
use sharedesktop_transport::{Connection, Notice, TransportError, send_welcome};
use sharedesktop_video::{Captured, Content, FrameSource, SourceError};

use desk::{Desk, Visitor};
use pacer::Pacer;
use stages::Stages;
use stream::{End, Prepared, Stream};

pub use network::{Listen, Reach, choose_address};
pub use pairing::pair;
pub use pattern::Pattern;
pub use platform::{local_network, screen_capture};

const MAX_REFRESH_MHZ: u32 = 60_000;
/// Letras de un motivo de cierre. El protocolo admite 256 bytes.
const MAX_REASON_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Tipo de imagen para el que se ajusta el códec.
    pub content: Content,
    /// Cuadros que se envían antes de despedirse. Sin valor, no hay límite.
    pub max_frames: Option<u64>,
}

#[derive(Debug)]
pub struct Summary {
    pub frames: u64,
    /// Cuadros que no se generaron porque el envío iba atrasado.
    pub omitted: u64,
    /// Imágenes que el codificador decidió no enviar.
    pub skipped: u64,
    /// Cuadros enviados sin que la pantalla cambiara.
    pub repeated: u64,
    pub stages: Stages,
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
        match serve_next(&desk, source, options) {
            Ok(summary) => {
                println!(
                    "Sesión terminada: {:?}\ncuadros {} | repetidos {} | omitidos {} | sin codificar {}\n{}",
                    summary.reason,
                    summary.frames,
                    summary.repeated,
                    summary.omitted,
                    summary.skipped,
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
    serve_next(&Desk::open(listener, store)?, source, options)
}

fn serve_next(
    desk: &Desk,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    let visitor = desk.next();
    let id = visitor.id;
    let result = serve_session(visitor, source, options);
    // Sin receptor no se conserva ninguna imagen de la pantalla.
    source.discard();
    desk.finish(id);
    result
}

fn serve_session(
    visitor: Visitor,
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
    let mut stream = Stream::new(source, &prepared, mode, options.content)
        .map_err(|error| TransportError::Internal(error.to_string()))?;
    let mut connection = Connection::start(Box::new(transport), |message| match message {
        Message::RequestKeyframe => Ok(Some(Notice::Keyframe)),
        Message::FrameDone(done) => Ok(Some(Notice::FrameDone(done, Instant::now()))),
        other => Err(TransportError::Unexpected(other.kind())),
    })?;

    let mut pacer = Pacer::new(Instant::now(), mode.refresh_mhz);
    let mut source_ended = false;
    let reason = match stream.run(
        &mut connection,
        &mut pacer,
        options.max_frames,
        &visitor.replaced,
    ) {
        Ok(End::Peer(reason)) => reason,
        Ok(End::Replaced) => "el mismo equipo abrió otra conexión".into(),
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
        omitted: pacer.omitted(),
        skipped: stream.skipped,
        repeated: stream.repeated,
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
