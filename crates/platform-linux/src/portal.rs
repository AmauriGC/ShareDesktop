//! Permiso para capturar, que la persona da en el diálogo del sistema.

use std::{
    future::poll_fn,
    os::fd::OwnedFd,
    pin::pin,
    sync::{Arc, mpsc as std_mpsc},
    task::Poll,
    thread::JoinHandle,
    time::Duration,
};

use ashpd::{
    desktop::{
        PersistMode, ResponseError, Session,
        screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
    },
    zbus::export::futures_core::Stream,
};
use sharedesktop_video::SourceError;
use tokio::{runtime::Runtime, sync::mpsc};

use crate::{capture::Remember, lock, shared::Shared};

/// Lo que se espera a que la persona responda el diálogo.
const DIALOG: Duration = Duration::from_secs(300);
/// Lo que se espera a cualquier otra respuesta del portal.
const REPLY: Duration = Duration::from_secs(10);
/// Solo para saber qué ofrece: puede retrasar la ventana de la aplicación.
const QUERY: Duration = Duration::from_secs(3);

type Remote = Result<OwnedFd, String>;
type Opened = Result<u32, SourceError>;

/// Un permiso en vigor. Al soltarlo se devuelve.
pub struct Portal {
    /// La pantalla elegida, para PipeWire.
    pub node: u32,
    /// `None` solo al soltarlo.
    requests: Option<mpsc::UnboundedSender<std_mpsc::Sender<Remote>>>,
    thread: Option<JoinHandle<()>>,
}

impl Portal {
    /// Pide permiso para copiar una pantalla y espera la respuesta.
    pub fn open(
        shared: Arc<Shared>,
        remember: Option<Box<dyn Remember>>,
    ) -> Result<Self, SourceError> {
        let (requests, orders) = mpsc::unbounded_channel();
        let (ready, answer) = std_mpsc::channel();
        let runtime = runtime().map_err(SourceError::Failed)?;
        let thread = std::thread::Builder::new()
            .name("portal".into())
            .spawn(move || runtime.block_on(run(&shared, remember, &ready, orders)))
            .map_err(|error| SourceError::Failed(error.to_string()))?;
        let node = answer
            .recv()
            .map_err(|_| SourceError::Failed("el portal no respondió".into()))??;
        Ok(Self {
            node,
            requests: Some(requests),
            thread: Some(thread),
        })
    }

    /// Una conexión nueva con PipeWire, que solo ve la pantalla elegida.
    pub fn remote(&self) -> Remote {
        let closed = || "el permiso terminó".to_string();
        let (reply, answer) = std_mpsc::channel();
        let requests = self.requests.as_ref().ok_or_else(closed)?;
        requests.send(reply).map_err(|_| closed())?;
        answer.recv().map_err(|_| closed())?
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn runtime() -> Result<Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

pub async fn within<F: Future>(limit: Duration, future: F) -> Result<F::Output, String> {
    tokio::time::timeout(limit, future)
        .await
        .map_err(|_| format!("el sistema no respondió en {} s", limit.as_secs()))
}

/// Si aquí se puede copiar una pantalla. Solo consulta: no abre el diálogo.
pub fn can_copy() -> Result<bool, String> {
    runtime()?.block_on(async {
        within(QUERY, async {
            let Ok(portal) = Screencast::new().await else {
                return false;
            };
            let sources = portal.available_source_types().await;
            let cursors = portal.available_cursor_modes().await;
            sources.is_ok_and(|sources| sources.contains(SourceType::MONITOR))
                && cursors.is_ok_and(|cursors| cursors.contains(CursorMode::METADATA))
                && lock::is_known().await
        })
        .await
    })
}

async fn run(
    shared: &Shared,
    remember: Option<Box<dyn Remember>>,
    ready: &std_mpsc::Sender<Opened>,
    orders: mpsc::UnboundedReceiver<std_mpsc::Sender<Remote>>,
) {
    let session = async {
        let portal = within(REPLY, Screencast::new())
            .await
            .map_err(SourceError::Failed)?
            .map_err(failed)?;
        let session = within(REPLY, portal.create_session(Default::default()))
            .await
            .map_err(SourceError::Failed)?
            .map_err(failed)?;
        Ok((portal, session))
    };
    let (portal, session) = match session.await {
        Ok(opened) => opened,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    if let Err(error) = follow(shared, &portal, &session, remember, ready, orders).await {
        let _ = ready.send(Err(error));
    }
    // Devuelve el permiso. Si GNOME ya la cerró, falla y da igual.
    let _ = within(QUERY, session.close()).await;
}

async fn follow(
    shared: &Shared,
    portal: &Screencast,
    session: &Session<Screencast>,
    mut remember: Option<Box<dyn Remember>>,
    ready: &std_mpsc::Sender<Opened>,
    mut orders: mpsc::UnboundedReceiver<std_mpsc::Sender<Remote>>,
) -> Result<(), SourceError> {
    let token = remember.as_mut().and_then(|remember| remember.take());
    let options = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        // Aparte de la imagen, para que mover solo el ratón también llegue.
        .set_cursor_mode(CursorMode::METADATA)
        .set_multiple(false)
        .set_restore_token(token.as_deref())
        .set_persist_mode(match remember {
            Some(_) => PersistMode::ExplicitlyRevoked,
            None => PersistMode::DoNot,
        });
    within(REPLY, portal.select_sources(session, options))
        .await
        .map_err(SourceError::Failed)?
        .and_then(|request| request.response())
        .map_err(failed)?;
    let closed = within(REPLY, session.receive_closed())
        .await
        .map_err(SourceError::Failed)?
        .map_err(failed)?;
    let streams = within(DIALOG, portal.start(session, None, Default::default()))
        .await
        // No contestar es no dar permiso.
        .map_err(|_| SourceError::Denied)?
        .and_then(|request| request.response())
        .map_err(failed)?;
    let node = streams
        .streams()
        .first()
        .ok_or_else(|| SourceError::Failed("el portal no entregó ninguna pantalla".into()))?
        .pipe_wire_node_id();
    // Antes de compartir nada: el anterior ya no sirve.
    if let Some(remember) = &mut remember
        && let Some(token) = streams.restore_token()
    {
        remember.save(token);
    }
    drop(streams);
    let _ = ready.send(Ok(node));

    let mut closed = pin!(closed);
    loop {
        let order = poll_fn(|context| {
            if closed.as_mut().poll_next(context).is_ready() {
                return Poll::Ready(None);
            }
            orders.poll_recv(context).map(Some)
        })
        .await;
        match order {
            None => {
                shared.end("se retiró el permiso para compartir la pantalla");
                return Ok(());
            }
            // Se soltó el permiso.
            Some(None) => return Ok(()),
            Some(Some(reply)) => {
                let remote = within(
                    REPLY,
                    portal.open_pipe_wire_remote(session, Default::default()),
                )
                .await
                .and_then(|remote| remote.map_err(|error| error.to_string()));
                let _ = reply.send(remote);
            }
        }
    }
}

fn failed(error: ashpd::Error) -> SourceError {
    match error {
        ashpd::Error::Response(ResponseError::Cancelled) => SourceError::Denied,
        error => SourceError::Failed(format!("el portal de pantalla falló: {error}")),
    }
}
