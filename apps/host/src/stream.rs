use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, FrameDone, Message, VideoFrame};
use sharedesktop_transport::{Connection, Notice, TransportError, now_us};
use sharedesktop_video::{
    Captured, Content, Encoded, Encoder, FrameSource, I420Frame, OpenH264Encoder, SourceError,
    Timing, VideoError,
};

use crate::{pacer::Pacer, stages::Stages};

const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Evita que un receptor que envía avisos sin parar detenga el video.
const MAX_NOTICES_PER_FRAME: usize = 32;
/// Espera con la pantalla quieta. También es lo que tardan en atenderse los
/// avisos del receptor.
const IDLE_WAIT: Duration = Duration::from_millis(50);
/// Veces que se repite la última imagen cuando la pantalla se detiene, para que
/// el códec mejore su calidad.
const REFINE_FRAMES: u32 = 4;
/// Cuadros que necesita el texto para volver a verse nítido tras un cuadro clave,
/// medidos con el ejemplo `comparar_modos`.
const REFINE_AFTER_KEYFRAME: u32 = 15;
/// Sin acceso durante más tiempo se envía negro: quien bloquea su equipo espera
/// que su escritorio deje de verse.
const BLANK_AFTER: Duration = Duration::from_secs(1);
/// Cuadros sin confirmar que se recuerdan. Un receptor que no confirma no debe
/// hacer crecer la memoria.
const MAX_UNCONFIRMED: usize = 256;

/// Estado de la fuente al conectarse un receptor.
pub struct Prepared {
    /// Imagen lista para enviar.
    pub image: Option<Timing>,
    /// No hay acceso a la pantalla.
    pub unavailable: bool,
}

/// Por qué terminó el envío.
pub enum End {
    Limit,
    Peer(String),
    /// Otra conexión del mismo equipo ocupa su lugar.
    Replaced,
    Resized,
    Source(SourceError),
}

/// Codifica y envía las imágenes de una fuente durante una sesión.
pub struct Stream<'a> {
    source: &'a mut dyn FrameSource,
    encoder: Box<dyn Encoder>,
    /// Se reutiliza para no reservar memoria en cada cuadro.
    data: Vec<u8>,
    black: I420Frame,
    /// Se envía negro en lugar de la imagen de la fuente.
    blank: bool,
    /// Desde cuándo no llega una imagen por falta de acceso.
    lost_since: Option<Instant>,
    /// Hay que enviar algo aunque la pantalla no cambie.
    resend: bool,
    refine_left: u32,
    refining: bool,
    prepared: Option<Timing>,
    /// Cuadros enviados sin confirmar, con el instante en que se capturaron.
    unconfirmed: VecDeque<(u64, Instant)>,
    pub sequence: u64,
    pub skipped: u64,
    pub repeated: u64,
    pub stages: Stages,
}

impl<'a> Stream<'a> {
    pub fn new(
        source: &'a mut dyn FrameSource,
        prepared: &Prepared,
        mode: DisplayMode,
        content: Content,
    ) -> Result<Self, VideoError> {
        let (width, height) = (mode.width.into(), mode.height.into());
        let frames_per_second = mode.refresh_mhz as f32 / 1000.0;
        let encoder = OpenH264Encoder::new(width, height, frames_per_second, content)?;
        let mut black = I420Frame::new(width, height)?;
        black.clear();
        if prepared.unavailable {
            println!("Sin acceso a la pantalla: se envía negro hasta recuperarla");
        }
        Ok(Self {
            source,
            encoder: Box::new(encoder),
            data: Vec::new(),
            black,
            blank: prepared.unavailable,
            lost_since: prepared.unavailable.then(Instant::now),
            resend: prepared.unavailable,
            refine_left: 0,
            refining: false,
            // Preparar la sesión no cuenta como retraso de la imagen.
            prepared: prepared.image.map(|timing| Timing {
                captured: Instant::now(),
                ..timing
            }),
            unconfirmed: VecDeque::new(),
            sequence: 0,
            skipped: 0,
            repeated: 0,
            stages: Stages::default(),
        })
    }

    pub fn run(
        &mut self,
        connection: &mut Connection,
        pacer: &mut Pacer,
        max_frames: Option<u64>,
        replaced: &AtomicBool,
    ) -> Result<End, TransportError> {
        let mut next_ping = Instant::now() + PING_INTERVAL;
        while max_frames.is_none_or(|max| self.sequence < max) {
            // En Windows `sleep` usa un temporizador más preciso que esperar en el canal.
            thread::sleep(pacer.until_due(Instant::now()));
            if replaced.load(Ordering::Relaxed) {
                return Ok(End::Replaced);
            }

            for _ in 0..MAX_NOTICES_PER_FRAME {
                match connection.poll() {
                    None => break,
                    Some(Notice::ReplyPong(timestamp_us)) => {
                        connection.send(&Message::Pong { timestamp_us })?;
                    }
                    Some(Notice::Keyframe) => {
                        self.encoder.request_keyframe();
                        self.resend = true;
                    }
                    Some(Notice::FrameDone(done, at)) => self.confirm(done, at),
                    Some(Notice::Wake) => {}
                    Some(Notice::Bye(reason)) => return Ok(End::Peer(reason)),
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
            let now = Instant::now();
            let tick = pacer.advance(now);
            let captured = match self.prepared.take() {
                Some(timing) => Ok(Captured::New(timing)),
                None => {
                    let wait = if self.resend {
                        Duration::ZERO
                    } else if self.refining && self.refine_left > 0 {
                        pacer.until_due(now)
                    } else {
                        IDLE_WAIT
                    };
                    self.source.next(tick, wait)
                }
            };
            match captured {
                Ok(Captured::New(timing)) => {
                    // Esperar un cambio no es ir atrasado; convertir y codificar, sí.
                    pacer.resume(timing.captured);
                    self.send_new(connection, &timing)?;
                }
                Ok(Captured::Unchanged) => {
                    pacer.resume(Instant::now());
                    self.send_unchanged(connection)?;
                }
                Ok(Captured::Unavailable) => {
                    pacer.resume(Instant::now());
                    if self.lost_since.is_none() {
                        println!("Se perdió el acceso a la pantalla; se intentará recuperar");
                        self.lost_since = Some(Instant::now());
                    }
                    self.send_unchanged(connection)?;
                }
                Ok(Captured::SizeChanged) => return Ok(End::Resized),
                Err(error) => return Ok(End::Source(error)),
            }
        }
        Ok(End::Limit)
    }

    fn send_new(
        &mut self,
        connection: &mut Connection,
        timing: &Timing,
    ) -> Result<(), TransportError> {
        if self.lost_since.take().is_some() {
            println!("Se recuperó el acceso a la pantalla");
        }
        if std::mem::take(&mut self.blank) {
            self.encoder.request_keyframe();
        }
        self.refine_left = self.refine_left.max(REFINE_FRAMES);
        self.refining = false;
        self.stages.capture.record(micros(timing.capture));
        if !timing.convert.is_zero() {
            self.stages.convert.record(micros(timing.convert));
        }
        if let Some(waited) = timing.waited {
            self.stages.waited.record(micros(waited));
        }
        self.send(connection, timing.captured)
    }

    /// Sin imagen nueva: decide si hay que repetir la última o pasar a negro.
    fn send_unchanged(&mut self, connection: &mut Connection) -> Result<(), TransportError> {
        if !self.blank
            && self
                .lost_since
                .is_some_and(|since| since.elapsed() >= BLANK_AFTER)
        {
            // Se olvida la imagen para que nada pueda volver a enviarla.
            self.source.discard();
            self.blank = true;
            self.refining = false;
            self.encoder.request_keyframe();
            self.resend = true;
        }
        if !self.resend {
            if self.refine_left == 0 || self.lost_since.is_some() {
                return Ok(());
            }
            self.refining = true;
        }
        let sent = self.sequence;
        self.send(connection, Instant::now())?;
        self.repeated += self.sequence - sent;
        Ok(())
    }

    /// Cada confirmación vale también para los cuadros anteriores.
    fn confirm(&mut self, done: FrameDone, at: Instant) {
        while let Some(&(sequence, captured)) = self.unconfirmed.front() {
            if sequence > done.sequence {
                return;
            }
            if sequence == done.sequence && done.shown {
                let total = at.saturating_duration_since(captured);
                self.stages.total.record(micros(total));
            }
            self.unconfirmed.pop_front();
        }
    }

    /// Envía la imagen actual, que cuenta desde `start`.
    fn send(&mut self, connection: &mut Connection, start: Instant) -> Result<(), TransportError> {
        let image = if self.blank {
            &self.black
        } else if let Some(image) = self.source.image() {
            image
        } else {
            return Ok(());
        };
        let begin = Instant::now();
        let encoded = self
            .encoder
            .encode(image, &mut self.data)
            .map_err(|error| TransportError::Internal(error.to_string()))?;
        let ready = Instant::now();
        let Encoded::Frame { keyframe } = encoded else {
            self.skipped += 1;
            return Ok(());
        };

        let message = Message::VideoFrame(VideoFrame {
            sequence: self.sequence,
            keyframe,
            data: std::mem::take(&mut self.data),
        });
        connection.send(&message)?;
        if let Message::VideoFrame(frame) = message {
            self.data = frame.data;
        }
        if self.unconfirmed.len() == MAX_UNCONFIRMED {
            self.unconfirmed.pop_front();
        }
        self.unconfirmed.push_back((self.sequence, start));
        self.sequence += 1;
        self.resend = false;
        self.refine_left = match (self.blank, keyframe) {
            (true, _) => 0,
            (false, true) => REFINE_AFTER_KEYFRAME,
            (false, false) => self.refine_left.saturating_sub(1),
        };
        self.stages.encode.record(micros(ready - begin));
        self.stages.send.record(micros(ready.elapsed()));
        Ok(())
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}
