use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use sharedesktop_protocol::{FrameDone, Message};

use crate::{Transport, TransportError};

const NOTICE_CAPACITY: usize = 16;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const SETTLE_TIMEOUT: Duration = Duration::from_millis(500);

/// Aviso del hilo que lee para el hilo que escribe.
#[derive(Debug)]
pub enum Notice {
    /// Hay que responder `Pong` con esta marca de tiempo.
    ReplyPong(u64),
    /// Hace falta un cuadro clave: el receptor lo pide y el host lo genera.
    Keyframe,
    /// El receptor terminó con un cuadro; llegó en ese instante.
    FrameDone(FrameDone, Instant),
    /// Hay algo que atender fuera de la conexión.
    Wake,
    /// El otro equipo se despidió. No hay más avisos.
    Bye(String),
    /// La lectura falló. No hay más avisos.
    Failed(TransportError),
}

/// Conexión ya saludada. Un hilo propio lee y solo el dueño escribe.
pub struct Connection {
    writer: Box<dyn Transport>,
    notices: Option<Receiver<Notice>>,
    sender: SyncSender<Notice>,
    reader: Option<JoinHandle<()>>,
}

impl Connection {
    /// `on_message` recibe, en el hilo de lectura, lo que no es `Ping`, `Pong` ni `Bye`.
    pub fn start(
        writer: Box<dyn Transport>,
        on_message: impl FnMut(Message) -> Result<Option<Notice>, TransportError> + Send + 'static,
    ) -> Result<Self, TransportError> {
        let transport = writer.try_clone()?;
        let (sender, notices) = sync_channel(NOTICE_CAPACITY);
        let reader = {
            let sender = sender.clone();
            std::thread::Builder::new()
                .name("lectura".into())
                .spawn(move || read_loop(transport, on_message, &sender))?
        };
        Ok(Self {
            writer,
            notices: Some(notices),
            sender,
            reader: Some(reader),
        })
    }

    pub fn send(&mut self, message: &Message) -> Result<(), TransportError> {
        self.writer.send(message)
    }

    /// Siguiente aviso, sin esperar.
    pub fn poll(&self) -> Option<Notice> {
        match self.notices.as_ref()?.try_recv() {
            Ok(notice) => Some(notice),
            Err(TryRecvError::Empty) => self.reader_failure(),
            Err(TryRecvError::Disconnected) => Some(Notice::Failed(TransportError::Closed)),
        }
    }

    /// Permite que otro hilo despierte al dueño de la conexión, sin esperar nunca.
    pub fn waker(&self) -> Waker {
        Waker(self.sender.clone())
    }

    /// El hilo de lectura siempre avisa antes de terminar, salvo por un fallo interno.
    fn reader_failure(&self) -> Option<Notice> {
        if !self.reader.as_ref()?.is_finished() {
            return None;
        }
        let last = self.notices.as_ref()?.try_recv();
        Some(last.unwrap_or(Notice::Failed(TransportError::Closed)))
    }

    /// Siguiente aviso, o `None` si se agota el tiempo.
    pub fn wait(&self, timeout: Duration) -> Option<Notice> {
        match self.notices.as_ref()?.recv_timeout(timeout) {
            Ok(notice) => Some(notice),
            Err(RecvTimeoutError::Timeout) => self.reader_failure(),
            Err(RecvTimeoutError::Disconnected) => Some(Notice::Failed(TransportError::Closed)),
        }
    }

    /// Se despide y espera a que el otro lado cierre. Cerrar con datos sin leer
    /// haría que el sistema descartara el `Bye` que va en camino.
    pub fn finish(mut self, reason: &str) -> Result<(), TransportError> {
        self.send(&Message::Bye {
            reason: reason.into(),
        })?;
        self.wait_for_end(CLOSE_TIMEOUT);
        Ok(())
    }

    /// Tras un error al enviar, comprueba si el otro lado ya se había despedido.
    pub fn settle(self, error: TransportError) -> Result<String, TransportError> {
        match self.wait_for_end(SETTLE_TIMEOUT) {
            Some(reason) => Ok(reason),
            None => Err(error),
        }
    }

    fn wait_for_end(&self, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.wait(deadline.saturating_duration_since(Instant::now())) {
                Some(Notice::Bye(reason)) => return Some(reason),
                Some(Notice::Failed(_)) | None => return None,
                Some(_) if Instant::now() >= deadline => return None,
                Some(_) => {}
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Waker(SyncSender<Notice>);

impl Waker {
    /// Con el canal lleno no hace falta: el dueño ya tiene avisos que atender.
    pub fn wake(&self) {
        let _ = self.0.try_send(Notice::Wake);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Sin canal, el hilo de lectura termina en cuanto quiera avisar de algo. No se
        // le espera: en Windows, cerrar no lo despierta y tardaría hasta 5 segundos.
        self.notices = None;
        self.writer.close();
    }
}

fn read_loop(
    mut transport: Box<dyn Transport>,
    mut on_message: impl FnMut(Message) -> Result<Option<Notice>, TransportError>,
    sender: &SyncSender<Notice>,
) {
    loop {
        let notice = match transport.recv() {
            Ok(Message::Ping { timestamp_us }) => Some(Notice::ReplyPong(timestamp_us)),
            Ok(Message::Pong { .. }) => None,
            Ok(Message::Bye { reason }) => Some(Notice::Bye(reason)),
            Ok(message) => on_message(message).unwrap_or_else(|error| Some(Notice::Failed(error))),
            Err(error) => Some(Notice::Failed(error)),
        };
        let Some(notice) = notice else { continue };
        let last = matches!(notice, Notice::Bye(_) | Notice::Failed(_));
        if sender.send(notice).is_err() || last {
            return;
        }
    }
}
