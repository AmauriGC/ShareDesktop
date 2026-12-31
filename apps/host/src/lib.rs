//! Lógica del equipo principal: atiende a un receptor y le envía cuadros.

mod pacer;
mod pattern;
mod platform;
mod stages;
mod stream;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_transport::{Connection, Notice, TcpTransport, TransportError, server_handshake};
use sharedesktop_video::{Captured, Content, FrameSource, SourceError};

use pacer::Pacer;
use stages::Stages;
use stream::{End, Prepared, Stream};

pub use pattern::Pattern;
pub use platform::screen_capture;

/// Solo el propio equipo, hasta tener TLS y emparejamiento.
pub const LISTEN_ADDR: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 7420);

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

/// Atiende receptores de uno en uno, hasta que falle el puerto o termine la fuente.
pub fn serve(
    listener: &TcpListener,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<(), TransportError> {
    check_loopback(listener)?;
    loop {
        let (stream, peer) = match listener.accept() {
            Ok(accepted) => accepted,
            // El receptor se fue antes de ser atendido.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        println!("Conexión desde {peer}");
        match serve_stream(stream, source, options) {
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
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    check_loopback(listener)?;
    let (stream, _) = listener.accept()?;
    serve_stream(stream, source, options)
}

fn check_loopback(listener: &TcpListener) -> Result<(), TransportError> {
    if listener.local_addr()?.ip().is_loopback() {
        return Ok(());
    }
    Err(TransportError::Io(io::Error::new(
        io::ErrorKind::InvalidInput,
        "el host solo puede escuchar en el propio equipo",
    )))
}

fn serve_stream(
    stream: TcpStream,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    let result = serve_session(stream, source, options);
    // Sin receptor no se conserva ninguna imagen de la pantalla.
    source.discard();
    result
}

fn serve_session(
    stream: TcpStream,
    source: &mut dyn FrameSource,
    options: &Options,
) -> Result<Summary, TransportError> {
    let mut transport = TcpTransport::new(stream)?;
    let mut prepared = Prepared {
        image: None,
        unavailable: false,
    };
    // El host decide la resolución y respeta la frecuencia del receptor.
    let (hello, mode) = server_handshake(&mut transport, |hello| {
        prepared = prepare(source).map_err(|error| short(&error))?;
        let (width, height) = source.size();
        let side = |side| u16::try_from(side).map_err(|_| "pantalla demasiado grande".to_string());
        Ok(DisplayMode {
            width: side(width)?,
            height: side(height)?,
            refresh_mhz: hello.mode.refresh_mhz.min(MAX_REFRESH_MHZ),
        })
    })?;
    println!(
        "Receptor {:?}: {}x{} a {} mHz",
        hello.name, mode.width, mode.height, mode.refresh_mhz
    );
    let mut stream = Stream::new(source, &prepared, mode, options.content)
        .map_err(|error| TransportError::Internal(error.to_string()))?;
    let mut connection = Connection::start(Box::new(transport), |message| match message {
        Message::RequestKeyframe => Ok(Some(Notice::Keyframe)),
        other => Err(TransportError::Unexpected(other.kind())),
    })?;

    let mut pacer = Pacer::new(Instant::now(), mode.refresh_mhz);
    let mut source_ended = false;
    let reason = match stream.run(&mut connection, &mut pacer, options.max_frames) {
        Ok(End::Peer(reason)) => reason,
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
