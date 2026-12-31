use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use sharedesktop_protocol::Message;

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
    /// El otro equipo se despidió. No hay más avisos.
    Bye(String),
    /// La lectura falló. No hay más avisos.
    Failed(TransportError),
}

/// Conexión ya saludada. Un hilo propio lee y solo el dueño escribe.
pub struct Connection {
    writer: Box<dyn Transport>,
    notices: Option<Receiver<Notice>>,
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
        let reader = std::thread::Builder::new()
            .name("lectura".into())
            .spawn(move || read_loop(transport, on_message, &sender))?;
        Ok(Self {
            writer,
            notices: Some(notices),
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
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Notice::Failed(TransportError::Closed)),
        }
    }

    /// Siguiente aviso, o `None` si se agota el tiempo.
    pub fn wait(&self, timeout: Duration) -> Option<Notice> {
        match self.notices.as_ref()?.recv_timeout(timeout) {
            Ok(notice) => Some(notice),
            Err(RecvTimeoutError::Timeout) => None,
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

impl Drop for Connection {
    fn drop(&mut self) {
        // Primero el canal: el hilo podría estar esperando sitio en él.
        self.notices = None;
        self.writer.close();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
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
