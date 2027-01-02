//! Permiso para capturar, que la persona da en el diálogo del sistema.

use std::{
    future::poll_fn,
    os::fd::OwnedFd,
    pin::{Pin, pin},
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
    zbus::{Connection, export::futures_core::Stream},
};
use sharedesktop_video::{Kind, SourceError};
use tokio::{
    runtime::Runtime,
    sync::{mpsc, oneshot},
};

use crate::{
    capture::Remember,
    keeper::{Desktop, Keeper, Memory, Order},
    lock,
    shared::Shared,
};

/// Lo que se espera a que la persona responda el diálogo.
const DIALOG: Duration = Duration::from_secs(300);
/// Lo que se espera a cualquier otra respuesta del portal.
const REPLY: Duration = Duration::from_secs(10);
/// Solo para saber qué ofrece: puede retrasar la ventana de la aplicación.
const QUERY: Duration = Duration::from_secs(3);

/// Con qué conectarse a la pantalla elegida.
pub struct Remote {
    pub connection: OwnedFd,
    pub node: u32,
}

/// Un permiso en vigor. Al soltarlo se devuelve.
pub struct Portal {
    /// `None` solo al soltarlo.
    requests: Option<mpsc::UnboundedSender<Order<Remote>>>,
    thread: Option<JoinHandle<()>>,
}

impl Portal {
    /// Pide permiso y espera la respuesta.
    pub fn open(
        kind: Kind,
        shared: Arc<Shared>,
        remember: Option<Box<dyn Remember>>,
    ) -> Result<Self, SourceError> {
        let (requests, orders) = mpsc::unbounded_channel();
        let (ready, answer) = std_mpsc::channel();
        let runtime = runtime().map_err(SourceError::Failed)?;
        let persist = match remember {
            Some(_) => PersistMode::ExplicitlyRevoked,
            // Mientras viva esta conexión: hace falta para seguir tras un bloqueo.
            None => PersistMode::Application,
        };
        let memory = remember.map_or(Memory::Here(None), Memory::Saved);
        let thread = std::thread::Builder::new()
            .name("portal".into())
            .spawn(move || {
                runtime.block_on(async {
                    match connect().await {
                        Ok(connection) => {
                            let desktop = PortalDesktop {
                                connection,
                                kind,
                                persist,
                                session: None,
                            };
                            Keeper::new(desktop, shared, memory, orders)
                                .run(&ready)
                                .await;
                        }
                        Err(reason) => {
                            let _ = ready.send(Err(SourceError::Failed(reason)));
                        }
                    }
                });
            })
            .map_err(|error| SourceError::Failed(error.to_string()))?;
        answer
            .recv()
            .map_err(|_| SourceError::Failed("el portal no respondió".into()))??;
        Ok(Self {
            requests: Some(requests),
            thread: Some(thread),
        })
    }

    /// Una conexión nueva con PipeWire, que solo ve la pantalla elegida.
    pub fn remote(&self) -> Result<Remote, String> {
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

/// Lo que se puede compartir aquí. Solo consulta: no abre el diálogo.
pub fn kinds() -> Result<Vec<Kind>, String> {
    runtime()?.block_on(async {
        within(QUERY, async {
            let Ok(portal) = Screencast::new().await else {
                return Vec::new();
            };
            let (Ok(sources), Ok(cursors), true) = (
                portal.available_source_types().await,
                portal.available_cursor_modes().await,
                lock::is_known().await,
            ) else {
                return Vec::new();
            };
            let mut kinds = vec![Kind::Copy, Kind::Extend];
            kinds.retain(|&kind| {
                let (source, cursor) = request(kind);
                sources.contains(source) && cursors.contains(cursor)
            });
            kinds
        })
        .await
    })
}

/// Qué se le pide al portal para cada cosa.
fn request(kind: Kind) -> (SourceType, CursorMode) {
    match kind {
        // Dentro de la imagen. Aparte, GNOME 50 avisa del cursor sin parar aunque no se
        // mueva, y cada aviso puede quitarle el turno a una imagen.
        Kind::Copy => (SourceType::MONITOR, CursorMode::EMBEDDED),
        // Aparte. Dentro, mover solo el ratón no genera imágenes en una pantalla nueva.
        Kind::Extend => (SourceType::VIRTUAL, CursorMode::METADATA),
    }
}

async fn connect() -> Result<Connection, String> {
    within(REPLY, Connection::session())
        .await?
        .map_err(|error| error.to_string())
}

struct PortalDesktop {
    /// La misma siempre: el portal olvida el permiso temporal cuando se cierra.
    connection: Connection,
    kind: Kind,
    persist: PersistMode,
    session: Option<Opened>,
}

struct Opened {
    portal: Screencast,
    session: Arc<Session<Screencast>>,
    closed: Pin<Box<dyn Future<Output = ()>>>,
    /// La pantalla elegida, para PipeWire.
    node: Option<u32>,
}

impl PortalDesktop {
    async fn start(&mut self) -> Result<&mut Opened, SourceError> {
        let portal = Screencast::with_connection(self.connection.clone());
        let portal = reply(portal).await?;
        let session = Arc::new(reply(portal.create_session(Default::default())).await?);
        let (listening, mut is_listening) = oneshot::channel();
        let mut closed: Pin<Box<dyn Future<Output = ()>>> = Box::pin({
            let session = session.clone();
            async move {
                // Si no se puede vigilar, se da por cerrada.
                if let Ok(signals) = session.receive_closed().await {
                    let _ = listening.send(());
                    let mut signals = pin!(signals);
                    poll_fn(|context| signals.as_mut().poll_next(context)).await;
                }
            }
        });
        // Se vigila desde antes de empezar, para no perder el aviso.
        let is_watched = within(
            REPLY,
            poll_fn(|context| {
                if closed.as_mut().poll(context).is_ready() {
                    return Poll::Ready(false);
                }
                Pin::new(&mut is_listening)
                    .poll(context)
                    .map(|watched| watched.is_ok())
            }),
        );
        let is_watched = is_watched.await;
        // Aunque falle queda guardada, para cerrarla.
        let opened = self.session.insert(Opened {
            portal,
            session,
            closed,
            node: None,
        });
        match is_watched {
            Ok(true) => Ok(opened),
            _ => Err(SourceError::Failed(
                "el portal cerró la captura al empezar".into(),
            )),
        }
    }
}

impl Desktop for PortalDesktop {
    type Remote = Remote;

    async fn open(&mut self, token: Option<&str>) -> Result<Option<String>, SourceError> {
        let (source, cursor) = request(self.kind);
        let options = SelectSourcesOptions::default()
            .set_sources(source)
            .set_cursor_mode(cursor)
            .set_multiple(false)
            .set_restore_token(token)
            .set_persist_mode(self.persist);
        let opened = self.start().await?;
        reply(opened.portal.select_sources(&opened.session, options))
            .await?
            .response()
            .map_err(failed)?;
        let start = opened
            .portal
            .start(&opened.session, None, Default::default());
        let streams = within(DIALOG, start)
            .await
            // No contestar es no dar permiso.
            .map_err(|_| SourceError::Denied)?
            .and_then(|request| request.response())
            .map_err(failed)?;
        let stream = streams
            .streams()
            .first()
            .ok_or_else(|| SourceError::Failed("el portal no entregó ninguna pantalla".into()))?;
        opened.node = Some(stream.pipe_wire_node_id());
        Ok(streams.restore_token().map(str::to_owned))
    }

    async fn remote(&mut self) -> Result<Remote, String> {
        let closed = "la captura está cerrada";
        let opened = self.session.as_ref().ok_or(closed)?;
        let node = opened.node.ok_or(closed)?;
        let remote = opened
            .portal
            .open_pipe_wire_remote(&opened.session, Default::default());
        let connection = within(REPLY, remote)
            .await?
            .map_err(|error| error.to_string())?;
        Ok(Remote { connection, node })
    }

    async fn closed(&mut self) {
        if let Some(opened) = &mut self.session {
            opened.closed.as_mut().await;
            // Ya terminó: no se le puede volver a preguntar.
            opened.closed = Box::pin(std::future::ready(()));
        }
    }

    async fn close(&mut self) {
        if let Some(opened) = self.session.take() {
            // Si GNOME ya la cerró, falla y da igual.
            let _ = within(QUERY, opened.session.close()).await;
        }
    }
}

async fn reply<T>(answer: impl Future<Output = ashpd::Result<T>>) -> Result<T, SourceError> {
    within(REPLY, answer)
        .await
        .map_err(SourceError::Failed)?
        .map_err(failed)
}

fn failed(error: ashpd::Error) -> SourceError {
    match error {
        ashpd::Error::Response(ResponseError::Cancelled) => SourceError::Denied,
        error => SourceError::Failed(format!("el portal de pantalla falló: {error}")),
    }
}
