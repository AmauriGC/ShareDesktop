//! Lógica del equipo principal: atiende a un receptor y le envía cuadros.

mod pacer;
mod source;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, Hello, Message};
use sharedesktop_transport::{
    Connection, Notice, TcpTransport, TransportError, now_us, server_handshake,
};

use pacer::Pacer;
use source::FrameSource;

/// Solo el propio equipo, hasta tener TLS y emparejamiento.
pub const LISTEN_ADDR: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 7420);

const MAX_REFRESH_MHZ: u32 = 60_000;
const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Evita que un receptor que envía avisos sin parar detenga el video.
const MAX_NOTICES_PER_FRAME: usize = 32;

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Cuadros que se envían antes de despedirse. Sin valor, no hay límite.
    pub max_frames: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub frames: u64,
    /// Cuadros que no se generaron porque el envío iba atrasado.
    pub omitted: u64,
    pub reason: String,
}

/// Atiende receptores de uno en uno, hasta que falle el puerto.
pub fn serve(listener: &TcpListener, options: &Options) -> Result<(), TransportError> {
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
        match serve_stream(stream, options) {
            Ok(summary) => println!(
                "Sesión terminada: {:?}. Cuadros enviados: {}, omitidos: {}",
                summary.reason, summary.frames, summary.omitted
            ),
            Err(error) => eprintln!("Sesión interrumpida: {error}"),
        }
    }
}

/// Atiende a un solo receptor.
pub fn serve_one(listener: &TcpListener, options: &Options) -> Result<Summary, TransportError> {
    check_loopback(listener)?;
    let (stream, _) = listener.accept()?;
    serve_stream(stream, options)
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

fn serve_stream(stream: TcpStream, options: &Options) -> Result<Summary, TransportError> {
    let mut transport = TcpTransport::new(stream)?;
    let (hello, mode) = server_handshake(&mut transport, choose_mode)?;
    println!(
        "Receptor {:?}: {}x{} a {} mHz",
        hello.name, mode.width, mode.height, mode.refresh_mhz
    );
    let mut connection = Connection::start(Box::new(transport), |message| match message {
        Message::RequestKeyframe => Ok(Some(Notice::Keyframe)),
        other => Err(TransportError::Unexpected(other.kind())),
    })?;

    let mut source = FrameSource::new();
    let mut pacer = Pacer::new(Instant::now(), mode.refresh_mhz);
    let result = stream_frames(&mut connection, &mut source, &mut pacer, options);
    let reason = match result {
        Ok(Some(reason)) => reason,
        Ok(None) => {
            connection.finish("fin de la transmisión")?;
            "límite de cuadros".into()
        }
        Err(error) => connection.settle(error)?,
    };
    Ok(Summary {
        frames: source.generated(),
        omitted: pacer.omitted(),
        reason,
    })
}

/// Acepta la resolución pedida y limita la frecuencia.
fn choose_mode(hello: &Hello) -> DisplayMode {
    DisplayMode {
        refresh_mhz: hello.mode.refresh_mhz.min(MAX_REFRESH_MHZ),
        ..hello.mode
    }
}

/// Devuelve el motivo si el receptor se despide, o `None` al llegar al límite.
fn stream_frames(
    connection: &mut Connection,
    source: &mut FrameSource,
    pacer: &mut Pacer,
    options: &Options,
) -> Result<Option<String>, TransportError> {
    let mut next_ping = Instant::now() + PING_INTERVAL;
    while options
        .max_frames
        .is_none_or(|max| source.generated() < max)
    {
        // En Windows `sleep` usa un temporizador más preciso que esperar en el canal.
        thread::sleep(pacer.until_due(Instant::now()));

        for _ in 0..MAX_NOTICES_PER_FRAME {
            match connection.poll() {
                None => break,
                Some(Notice::ReplyPong(timestamp_us)) => {
                    connection.send(&Message::Pong { timestamp_us })?;
                }
                Some(Notice::Keyframe) => source.request_keyframe(),
                Some(Notice::Bye(reason)) => return Ok(Some(reason)),
                Some(Notice::Failed(error)) => return Err(error),
            }
        }
        if Instant::now() >= next_ping {
            connection.send(&Message::Ping {
                timestamp_us: now_us(),
            })?;
            next_ping = Instant::now() + PING_INTERVAL;
        }

        pacer.advance(Instant::now());
        connection.send(source.next_frame(now_us()))?;
    }
    Ok(None)
}
