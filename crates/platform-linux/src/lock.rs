//! Si la sesión está bloqueada, según GNOME. No se deduce de que dejen de llegar
//! imágenes: la captura seguiría con la pantalla de bloqueo.

use std::{
    future::poll_fn,
    pin::pin,
    sync::{Arc, mpsc},
    task::Poll,
    time::Duration,
};

use ashpd::zbus::{self, Connection, Proxy, export::futures_core::Stream};
use tokio::sync::oneshot;

use crate::{portal::within, shared::Shared};

const NAME: &str = "org.gnome.ScreenSaver";
const PATH: &str = "/org/gnome/ScreenSaver";
/// GNOME contesta al momento. Si no, no se puede saber y no se comparte.
const REPLY: Duration = Duration::from_secs(3);

/// Vigila el bloqueo mientras exista.
pub struct LockWatch(
    #[expect(dead_code, reason = "al soltarlo termina el hilo")] oneshot::Sender<()>,
);

async fn proxy() -> zbus::Result<Proxy<'static>> {
    let connection = Connection::session().await?;
    Proxy::new(&connection, NAME, PATH, NAME).await
}

async fn is_locked(proxy: &Proxy<'_>) -> Result<bool, String> {
    within(REPLY, proxy.call::<_, _, bool>("GetActive", &()))
        .await?
        .map_err(|error| error.to_string())
}

/// Si en este sistema se puede saber.
pub async fn is_known() -> bool {
    let Ok(Ok(proxy)) = within(REPLY, proxy()).await else {
        return false;
    };
    is_locked(&proxy).await.is_ok()
}

/// Empieza a vigilar. Al volver, `shared` ya sabe si está bloqueada.
pub fn watch(shared: Arc<Shared>) -> Result<LockWatch, String> {
    let (stop, stopped) = oneshot::channel();
    let (ready, answer) = mpsc::channel();
    let runtime = crate::portal::runtime()?;
    std::thread::Builder::new()
        .name("bloqueo".into())
        .spawn(move || {
            let result = runtime.block_on(follow(&shared, &ready, stopped));
            if let Err(reason) = result {
                // Si ya no se puede saber, no se comparte.
                shared.end(format!(
                    "no se puede saber si la sesión está bloqueada: {reason}"
                ));
                let _ = ready.send(Err(reason));
            }
        })
        .map_err(|error| error.to_string())?;
    answer
        .recv()
        .map_err(|_| "se cerró la vigilancia".to_string())?
        .map(|()| LockWatch(stop))
}

async fn follow(
    shared: &Shared,
    ready: &mpsc::Sender<Result<(), String>>,
    stopped: oneshot::Receiver<()>,
) -> Result<(), String> {
    let text = |error: zbus::Error| error.to_string();
    let proxy = within(REPLY, proxy()).await?.map_err(text)?;
    // Primero se escucha y luego se pregunta: así no se pierde un cambio entre medias.
    let signals = within(REPLY, proxy.receive_signal("ActiveChanged"))
        .await?
        .map_err(text)?;
    let owners = within(REPLY, proxy.receive_owner_changed())
        .await?
        .map_err(text)?;
    shared.set_locked(is_locked(&proxy).await?);
    let _ = ready.send(Ok(()));

    let (mut signals, mut owners, mut stopped) = (pin!(signals), pin!(owners), pin!(stopped));
    loop {
        let next = poll_fn(|context| -> Poll<Result<Next, String>> {
            if stopped.as_mut().poll(context).is_ready() {
                return Poll::Ready(Ok(Next::Stop));
            }
            if let Poll::Ready(owner) = owners.as_mut().poll_next(context) {
                let owner = owner.ok_or("se perdió la conexión con el escritorio")?;
                return Poll::Ready(Ok(Next::Ask(owner.is_some())));
            }
            signals.as_mut().poll_next(context).map(|signal| {
                let signal = signal.ok_or("se perdió la conexión con el escritorio")?;
                let locked = signal.body().deserialize::<bool>();
                Ok(Next::Locked(
                    locked.map_err(|_| "aviso de bloqueo ilegible".to_string())?,
                ))
            })
        })
        .await;
        match next? {
            Next::Stop => return Ok(()),
            Next::Locked(locked) => shared.set_locked(locked),
            Next::Ask(is_running) => {
                // Quien avisa es un ayudante de GNOME, que puede reiniciarse. Mientras no
                // se sepa, se trata como bloqueada.
                if !is_running {
                    shared.set_locked(true);
                }
                // Preguntar lo vuelve a arrancar.
                shared.set_locked(is_locked(&proxy).await?);
            }
        }
    }
}

enum Next {
    Stop,
    Locked(bool),
    /// Cambió quién avisa. Dice si ya hay otro.
    Ask(bool),
}
