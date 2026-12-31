//! Lógica del equipo principal: atiende a un receptor y le envía cuadros.

mod pacer;
mod pattern;
mod stages;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, Message, VideoFrame};
use sharedesktop_transport::{
    Connection, Notice, TcpTransport, TransportError, now_us, server_handshake,
};
use sharedesktop_video::{Encoded, Encoder, OpenH264Encoder, VideoError, check_size};

use pacer::Pacer;
use pattern::Pattern;
use stages::Stages;

/// Solo el propio equipo, hasta tener TLS y emparejamiento.
pub const LISTEN_ADDR: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 7420);

const MAX_REFRESH_MHZ: u32 = 60_000;
const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Evita que un receptor que envía avisos sin parar detenga el video.
const MAX_NOTICES_PER_FRAME: usize = 32;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Medidas del video: lados pares, dentro de los límites del códec.
    pub width: u16,
    pub height: u16,
    /// Cuadros que se envían antes de despedirse. Sin valor, no hay límite.
    pub max_frames: Option<u64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            max_frames: None,
        }
    }
}

#[derive(Debug)]
pub struct Summary {
    pub frames: u64,
    /// Cuadros que no se generaron porque el envío iba atrasado.
    pub omitted: u64,
    /// Imágenes que el codificador decidió no enviar.
    pub skipped: u64,
    pub stages: Stages,
    pub reason: String,
}

/// Atiende receptores de uno en uno, hasta que falle el puerto.
pub fn serve(listener: &TcpListener, options: &Options) -> Result<(), TransportError> {
    check_loopback(listener)?;
    check_size(options.width.into(), options.height.into()).map_err(internal)?;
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
                "Sesión terminada: {:?}\ncuadros {} | omitidos {} | sin codificar {}\n{}",
                summary.reason, summary.frames, summary.omitted, summary.skipped, summary.stages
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

fn internal(error: VideoError) -> TransportError {
    TransportError::Internal(error.to_string())
}

fn serve_stream(stream: TcpStream, options: &Options) -> Result<Summary, TransportError> {
    let mut transport = TcpTransport::new(stream)?;
    // El host decide la resolución y respeta la frecuencia del receptor.
    let (hello, mode) = server_handshake(&mut transport, |hello| DisplayMode {
        width: options.width,
        height: options.height,
        refresh_mhz: hello.mode.refresh_mhz.min(MAX_REFRESH_MHZ),
    })?;
    println!(
        "Receptor {:?}: {}x{} a {} mHz",
        hello.name, mode.width, mode.height, mode.refresh_mhz
    );
    let mut stream = Stream::new(mode).map_err(internal)?;
    let mut connection = Connection::start(Box::new(transport), |message| match message {
        Message::RequestKeyframe => Ok(Some(Notice::Keyframe)),
        other => Err(TransportError::Unexpected(other.kind())),
    })?;

    let mut pacer = Pacer::new(Instant::now(), mode.refresh_mhz);
    let reason = match stream.run(&mut connection, &mut pacer, options.max_frames) {
        Ok(Some(reason)) => reason,
        Ok(None) => {
            connection.finish("fin de la transmisión")?;
            "límite de cuadros".into()
        }
        Err(error) => connection.settle(error)?,
    };
    Ok(Summary {
        frames: stream.sequence,
        omitted: pacer.omitted(),
        skipped: stream.skipped,
        stages: stream.stages,
        reason,
    })
}

/// Genera, codifica y envía el video de una sesión.
struct Stream {
    pattern: Pattern,
    encoder: Box<dyn Encoder>,
    /// Se reutiliza para no reservar memoria en cada cuadro.
    data: Vec<u8>,
    sequence: u64,
    skipped: u64,
    stages: Stages,
}

impl Stream {
    fn new(mode: DisplayMode) -> Result<Self, VideoError> {
        let (width, height) = (mode.width.into(), mode.height.into());
        let frames_per_second = mode.refresh_mhz as f32 / 1000.0;
        Ok(Self {
            pattern: Pattern::new(width, height)?,
            encoder: Box::new(OpenH264Encoder::new(width, height, frames_per_second)?),
            data: Vec::new(),
            sequence: 0,
            skipped: 0,
            stages: Stages::default(),
        })
    }

    /// Devuelve el motivo si el receptor se despide, o `None` al llegar al límite.
    fn run(
        &mut self,
        connection: &mut Connection,
        pacer: &mut Pacer,
        max_frames: Option<u64>,
    ) -> Result<Option<String>, TransportError> {
        let mut next_ping = Instant::now() + PING_INTERVAL;
        while max_frames.is_none_or(|max| self.sequence < max) {
            // En Windows `sleep` usa un temporizador más preciso que esperar en el canal.
            thread::sleep(pacer.until_due(Instant::now()));

            for _ in 0..MAX_NOTICES_PER_FRAME {
                match connection.poll() {
                    None => break,
                    Some(Notice::ReplyPong(timestamp_us)) => {
                        connection.send(&Message::Pong { timestamp_us })?;
                    }
                    Some(Notice::Keyframe) => self.encoder.request_keyframe(),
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

            // El turno se decide aquí: lo que se omite no llega a codificarse.
            let tick = pacer.advance(Instant::now());
            self.send_frame(connection, tick)?;
        }
        Ok(None)
    }

    fn send_frame(&mut self, connection: &mut Connection, tick: u64) -> Result<(), TransportError> {
        let timestamp_us = now_us();
        let start = Instant::now();
        let image = self.pattern.draw(tick, self.sequence);
        let generated = Instant::now();
        let encoded = self
            .encoder
            .encode(image, &mut self.data)
            .map_err(internal)?;
        let ready = Instant::now();
        let Encoded::Frame { keyframe } = encoded else {
            self.skipped += 1;
            return Ok(());
        };

        let message = Message::VideoFrame(VideoFrame {
            sequence: self.sequence,
            timestamp_us,
            sent_us: now_us(),
            keyframe,
            data: std::mem::take(&mut self.data),
        });
        connection.send(&message)?;
        if let Message::VideoFrame(frame) = message {
            self.data = frame.data;
        }
        self.sequence += 1;

        let micros = |duration: Duration| u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        self.stages.generate.record(micros(generated - start));
        self.stages.encode.record(micros(ready - generated));
        self.stages.send.record(micros(ready.elapsed()));
        Ok(())
    }
}
