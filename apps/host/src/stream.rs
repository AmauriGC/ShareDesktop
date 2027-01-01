use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_control::{Event, NotApplied, QualityChange, Status};
use sharedesktop_protocol::{DisplayMode, Message, VideoFrame};
use sharedesktop_security::SecurityError;
use sharedesktop_transport::{Connection, Notice, TransportError, now_us};
use sharedesktop_video::{
    Captured, Encoded, EncoderSettings, FrameSource, I420Frame, KEYFRAME_INTERVAL, SourceError,
    Timing, VideoError, default_bitrate,
};

use crate::{
    Options, encoder::VideoEncoder, flow::Flow, keyframes::FrameWeights, pacer::Pacer,
    pulse::Pulse, quality, refresh_mhz, stages::Stages,
};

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
/// Cada cuánto se comprueba que el receptor sigue emparejado.
const PAIRED_INTERVAL: Duration = Duration::from_secs(1);
/// Veces seguidas que puede fallar esa comprobación. Leer la lista mientras otro
/// programa la cambia puede fallar una vez; si no se puede saber, se corta.
const MAX_PAIRED_FAILURES: u32 = 3;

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
    /// El usuario olvidó el equipo durante la sesión.
    Forgotten,
    Resized,
    /// Lo pidió quien controla el programa.
    Stopped,
    Source(SourceError),
}

/// Motivos para cortar la sesión que no vienen de la conexión.
pub struct Guard<'a> {
    pub replaced: &'a AtomicBool,
    pub is_paired: &'a dyn Fn() -> Result<bool, SecurityError>,
}

/// Codifica y envía las imágenes de una fuente durante una sesión.
pub struct Stream<'a> {
    source: &'a mut dyn FrameSource,
    pub encoder: VideoEncoder,
    /// Se reutiliza para no reservar memoria en cada cuadro.
    data: Vec<u8>,
    black: I420Frame,
    /// Se envía negro en lugar de la imagen de la fuente.
    blank: bool,
    /// Desde cuándo no llega una imagen por falta de acceso.
    lost_since: Option<Instant>,
    /// Cuándo se ocultó la pantalla, si el negro todavía no se envió.
    hidden: Option<Instant>,
    /// Hay que enviar algo aunque la pantalla no cambie.
    resend: bool,
    refine_left: u32,
    refining: bool,
    /// Imagen ya capturada que todavía no se envió.
    held: Option<Timing>,
    flow: Flow,
    pacer: Pacer,
    refresh_mhz: u32,
    /// La mayor frecuencia que admite el receptor.
    limit_mhz: u32,
    options: &'a mut Options,
    /// Solo cuando alguien controla el programa.
    pulse: Option<Pulse>,
    /// Se está esperando a que el receptor confirme.
    blocked: bool,
    next_look: Instant,
    pub omitted_network: u64,
    pub weights: FrameWeights,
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
        limit_mhz: u32,
        options: &'a mut Options,
    ) -> Result<Self, VideoError> {
        let (width, height) = (mode.width.into(), mode.height.into());
        let settings = encoder_settings((width, height), mode.refresh_mhz, options.mbps);
        let encoder = VideoEncoder::new(settings, options)?;
        let mut black = I420Frame::new(width, height)?;
        black.clear();
        if prepared.unavailable {
            let message = "Sin acceso a la pantalla: se envía negro hasta recuperarla";
            options.reporter.say(message);
        }
        let delivered = source.delivered();
        Ok(Self {
            source,
            encoder,
            data: Vec::new(),
            black,
            blank: prepared.unavailable,
            lost_since: prepared.unavailable.then(Instant::now),
            hidden: None,
            resend: prepared.unavailable,
            refine_left: 0,
            refining: false,
            // Preparar la sesión no cuenta como retraso de la imagen.
            held: prepared.image.map(|timing| Timing {
                captured: Instant::now(),
                ..timing
            }),
            flow: Flow::new(options.max_in_flight),
            pacer: Pacer::new(Instant::now(), mode.refresh_mhz),
            refresh_mhz: mode.refresh_mhz,
            limit_mhz,
            pulse: options
                .reporter
                .is_control()
                .then(|| Pulse::new(Instant::now(), delivered)),
            options,
            blocked: false,
            next_look: Instant::now(),
            omitted_network: 0,
            weights: FrameWeights::default(),
            sequence: 0,
            skipped: 0,
            repeated: 0,
            stages: Stages::default(),
        })
    }

    pub fn omitted_encoding(&self) -> u64 {
        self.pacer.omitted()
    }

    pub fn size(&self) -> (usize, usize) {
        self.source.size()
    }

    pub fn delivered(&self) -> Option<u64> {
        self.source.delivered()
    }

    pub fn run(
        &mut self,
        connection: &mut Connection,
        max_frames: Option<u64>,
        guard: &Guard,
    ) -> Result<End, TransportError> {
        self.pacer = Pacer::new(Instant::now(), self.refresh_mhz);
        let mut next_ping = Instant::now() + PING_INTERVAL;
        let mut next_paired = Instant::now() + PAIRED_INTERVAL;
        let mut paired_failures = 0;
        while max_frames.is_none_or(|max| self.sequence < max) {
            // En Windows `sleep` usa un temporizador más preciso que esperar en el canal.
            thread::sleep(self.pacer.until_due(Instant::now()));
            if guard.replaced.load(Ordering::Relaxed) {
                return Ok(End::Replaced);
            }
            if self.options.controls.is_stopped() {
                return Ok(End::Stopped);
            }
            if let Some(change) = self.options.controls.take_quality() {
                self.change_quality(change);
            }
            self.report();

            for _ in 0..MAX_NOTICES_PER_FRAME {
                let Some(notice) = connection.poll() else {
                    break;
                };
                if let Some(end) = self.attend(connection, notice)? {
                    return Ok(end);
                }
            }
            if Instant::now() >= next_ping {
                connection.send(&Message::Ping {
                    timestamp_us: now_us(),
                })?;
                next_ping = Instant::now() + PING_INTERVAL;
            }
            if Instant::now() >= next_paired {
                paired_failures = match (guard.is_paired)() {
                    Ok(true) => 0,
                    Ok(false) => return Ok(End::Forgotten),
                    Err(_) => paired_failures + 1,
                };
                if paired_failures == MAX_PAIRED_FAILURES {
                    return Ok(End::Forgotten);
                }
                next_paired = Instant::now() + PAIRED_INTERVAL;
            }

            // Un cuadro clave pedido y el negro no esperan a la red: sin el primero el
            // receptor no puede seguir, y la privacidad va antes que el retraso.
            if self.flow.is_full(Instant::now()) && !self.resend {
                if let Some(end) = self.wait_for_room(connection)? {
                    return Ok(end);
                }
                continue;
            }
            if let Some(end) = self.take_turn(connection)? {
                return Ok(end);
            }
        }
        Ok(End::Limit)
    }

    /// Cambia los Mbps y la frecuencia sin desconectar. El primer cuadro del nuevo
    /// codificador es clave y del mismo tamaño: el receptor sigue sin notarlo.
    fn change_quality(&mut self, change: QualityChange) {
        let previous = (self.options.mbps, self.options.hz);
        let mut rejected = quality::apply(self.options, change);
        if previous != (self.options.mbps, self.options.hz) {
            let rate = refresh_mhz(self.limit_mhz, self.options.hz);
            let size = (self.black.width(), self.black.height());
            let settings = encoder_settings(size, rate, self.options.mbps);
            match self.encoder.change(settings) {
                Ok(()) => {
                    self.refresh_mhz = rate;
                    self.pacer.set_rate(Instant::now(), rate);
                    self.resend_as_keyframe();
                }
                Err(error) => {
                    (self.options.mbps, self.options.hz) = previous;
                    rejected.push(NotApplied {
                        opcion: "calidad".into(),
                        motivo: error.to_string(),
                    });
                }
            }
        }
        self.options.reporter.event(Event::Quality {
            mbps: self.options.mbps,
            hz: Some(self.refresh_mhz / 1000),
            sin_aplicar: rejected,
        });
    }

    /// Cuenta cómo va la sesión, una vez por segundo.
    fn report(&mut self) {
        crate::tell_access(self.source, &self.options.reporter);
        let delivered = self.source.delivered();
        let status = self
            .pulse
            .as_mut()
            .and_then(|pulse| pulse.take(Instant::now(), delivered));
        if let Some(status) = status {
            self.options.reporter.event(Event::Status(Status {
                omitidos_codificar: self.omitted_encoding(),
                omitidos_red: self.omitted_network,
                etapas: self.stages.medians(),
                ..status
            }));
        }
    }

    fn attend(
        &mut self,
        connection: &mut Connection,
        notice: Notice,
    ) -> Result<Option<End>, TransportError> {
        match notice {
            Notice::ReplyPong(timestamp_us) => connection.send(&Message::Pong { timestamp_us })?,
            Notice::Keyframe => self.resend_as_keyframe(),
            Notice::FrameDone(done, at) => {
                if let Some(delay) = self.flow.confirm(done, at) {
                    self.stages.total.record(micros(delay.total));
                    if let Some(pulse) = &mut self.pulse {
                        pulse.confirmed(micros(delay.total));
                    }
                    self.stages.network.record(micros(delay.network));
                }
            }
            Notice::Wake => {}
            Notice::Bye(reason) => return Ok(Some(End::Peer(reason))),
            Notice::Failed(error) => return Err(error),
        }
        Ok(None)
    }

    /// Espera una confirmación sin codificar nada. Mientras tanto vigila la pantalla,
    /// porque perder el acceso obliga a enviar negro aunque la red no avance.
    fn wait_for_room(
        &mut self,
        connection: &mut Connection,
    ) -> Result<Option<End>, TransportError> {
        let now = Instant::now();
        if !self.blocked {
            self.blocked = true;
            // Lo perdido hasta aquí no es culpa de la red.
            self.pacer.settle(now);
            self.next_look = now + IDLE_WAIT;
        }
        if now >= self.next_look {
            match self.source.next(self.pacer.tick(), Duration::ZERO) {
                Ok(Captured::New(timing)) => {
                    self.recovered();
                    self.held = Some(timing);
                }
                Ok(Captured::Unchanged) => self.blank_if_lost(),
                Ok(Captured::Unavailable) => {
                    self.lose_access();
                    self.blank_if_lost();
                }
                Ok(Captured::Hidden(since)) => self.hide(since),
                Ok(Captured::SizeChanged) => return Ok(Some(End::Resized)),
                Err(error) => return Ok(Some(End::Source(error))),
            }
            self.next_look = Instant::now() + IDLE_WAIT;
            if self.resend {
                return Ok(None);
            }
        }
        // La confirmación despierta al momento.
        let timeout = self.next_look.saturating_duration_since(Instant::now());
        match connection.wait(timeout) {
            Some(notice) => self.attend(connection, notice),
            None => Ok(None),
        }
    }

    /// Captura, codifica y envía lo que toque en este turno.
    fn take_turn(&mut self, connection: &mut Connection) -> Result<Option<End>, TransportError> {
        // El turno se decide aquí: lo que se omite no llega a codificarse.
        let now = Instant::now();
        let waited_for_network = if std::mem::take(&mut self.blocked) {
            self.pacer.skip_lost(now)
        } else {
            0
        };
        let tick = self.pacer.advance(now);
        let wait = if self.resend || self.held.is_some() {
            Duration::ZERO
        } else if self.refining && self.refine_left > 0 {
            self.pacer.until_due(now)
        } else {
            IDLE_WAIT
        };
        let captured = match self.source.next(tick, wait) {
            // No hay nada más nuevo que lo que ya se capturó.
            Ok(Captured::Unchanged) => match self.held.take() {
                Some(timing) => Ok(Captured::New(timing)),
                None => Ok(Captured::Unchanged),
            },
            captured => captured,
        };
        match captured {
            Ok(Captured::New(timing)) => {
                // Sin imagen nueva no se habría enviado nada: solo entonces se perdieron.
                self.omitted_network += waited_for_network;
                // Esperar un cambio no es ir atrasado; convertir y codificar, sí.
                self.pacer.resume(timing.captured);
                self.held = None;
                self.send_new(connection, &timing)?;
            }
            Ok(Captured::Unchanged) => {
                self.pacer.resume(Instant::now());
                self.send_unchanged(connection)?;
            }
            Ok(Captured::Unavailable) => {
                self.pacer.resume(Instant::now());
                self.lose_access();
                self.send_unchanged(connection)?;
            }
            Ok(Captured::Hidden(since)) => {
                self.pacer.resume(Instant::now());
                self.hide(since);
                self.send_unchanged(connection)?;
            }
            Ok(Captured::SizeChanged) => return Ok(Some(End::Resized)),
            Err(error) => return Ok(Some(End::Source(error))),
        }
        Ok(None)
    }

    fn resend_as_keyframe(&mut self) {
        self.request_keyframe();
        self.resend = true;
    }

    fn request_keyframe(&mut self) {
        self.encoder.request_keyframe();
        self.weights.request();
    }

    fn lose_access(&mut self) {
        self.held = None;
        if self.lost_since.is_none() {
            self.options
                .reporter
                .say("Se perdió el acceso a la pantalla; se intentará recuperar");
            self.lost_since = Some(Instant::now());
        }
    }

    /// La sesión se bloqueó o el sistema cortó la captura: negro ya, sin el margen de una
    /// interrupción corta. La fuente cuenta por qué cuando lo sabe.
    fn hide(&mut self, since: Instant) {
        self.held = None;
        self.lost_since.get_or_insert(since);
        if !self.blank {
            self.hidden = Some(since);
            self.go_black();
        }
    }

    fn recovered(&mut self) {
        if self.lost_since.take().is_some() {
            self.options
                .reporter
                .say("Se recuperó el acceso a la pantalla");
        }
    }

    /// Pasa a negro si hace demasiado que no hay acceso.
    fn blank_if_lost(&mut self) {
        if !self.blank
            && self
                .lost_since
                .is_some_and(|since| since.elapsed() >= BLANK_AFTER)
        {
            self.go_black();
        }
    }

    fn go_black(&mut self) {
        // Se olvida la imagen para que nada pueda volver a enviarla.
        self.source.discard();
        self.blank = true;
        self.refining = false;
        self.resend_as_keyframe();
    }

    fn send_new(
        &mut self,
        connection: &mut Connection,
        timing: &Timing,
    ) -> Result<(), TransportError> {
        self.recovered();
        if std::mem::take(&mut self.blank) {
            self.request_keyframe();
        }
        self.refine_left = self.refine_left.max(REFINE_FRAMES);
        self.refining = false;
        // Si solo se movió el puntero no se trajo ninguna imagen.
        if !timing.capture.is_zero() {
            self.stages.capture.record(micros(timing.capture));
        }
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
        self.blank_if_lost();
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
        let (encoded, replaced) = self
            .encoder
            .encode(image, &mut self.data)
            .map_err(|error| TransportError::Internal(error.to_string()))?;
        let ready = Instant::now();
        if replaced {
            self.weights.request();
        }
        let Encoded::Frame { keyframe } = encoded else {
            self.skipped += 1;
            return Ok(());
        };

        let message = Message::VideoFrame(VideoFrame {
            sequence: self.sequence,
            keyframe,
            data: std::mem::take(&mut self.data),
        });
        self.pacer.settle(ready);
        connection.send(&message)?;
        // Enviar solo tarda si el sistema ya no admite más datos para la red.
        self.omitted_network += self.pacer.skip_lost(Instant::now());
        if let Message::VideoFrame(frame) = message {
            self.weights.record(keyframe, frame.data.len());
            if let Some(pulse) = &mut self.pulse {
                pulse.sent(frame.data.len());
            }
            self.data = frame.data;
        }
        if let Some(since) = self.hidden.take() {
            self.options.reporter.console(&format!(
                "Negro enviado {:.1} ms después de ocultarse la pantalla",
                since.elapsed().as_secs_f64() * 1000.0
            ));
        }
        self.flow.sent(self.sequence, start, ready);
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

/// El intervalo entre cuadros clave es siempre el mismo, también al cambiar la calidad.
fn encoder_settings(
    (width, height): (usize, usize),
    refresh_mhz: u32,
    mbps: Option<u32>,
) -> EncoderSettings {
    EncoderSettings {
        width,
        height,
        frames_per_second: refresh_mhz as f32 / 1000.0,
        bitrate: mbps.map_or_else(
            || default_bitrate(width, height),
            |mbps| mbps.saturating_mul(1_000_000),
        ),
        keyframe_interval: KEYFRAME_INTERVAL,
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}
