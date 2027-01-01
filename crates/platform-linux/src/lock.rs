//! Si la sesión está bloqueada. No se deduce de que dejen de llegar imágenes: también
//! ocurre al retirar el permiso.
//!
//! Se pregunta a dos. `systemd-logind` sabe si hay contraseña de por medio, y GNOME se lo
//! dice a la vez que corta las capturas. El protector de pantalla de GNOME cuenta además
//! cuando no la hay, pero avisa al terminar su animación y a veces no avisa.

use std::{
    future::poll_fn,
    pin::{Pin, pin},
    sync::{Arc, mpsc},
    task::Poll,
    time::Duration,
};

use ashpd::zbus::{
    self, Connection, Message, Proxy,
    export::futures_core::Stream,
    wire::{OwnedObjectPath, OwnedVariant},
};
use tokio::sync::oneshot;

use crate::{
    portal::within,
    shared::{Shared, Witness},
};

const SHIELD: &str = "org.gnome.ScreenSaver";
const SHIELD_PATH: &str = "/org/gnome/ScreenSaver";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
/// La sesión gráfica de quien ejecuta el programa.
const OWN_SESSION: &str = "/org/freedesktop/login1/session/auto";
const LOGIND_SESSION: &str = "org.freedesktop.login1.Session";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Contestan al momento. Si no, no se puede saber y no se comparte.
const REPLY: Duration = Duration::from_secs(3);

/// Vigila el bloqueo mientras exista.
pub struct LockWatch(
    #[expect(dead_code, reason = "al soltarlo termina el hilo")] oneshot::Sender<()>,
);

/// Uno de los dos a los que se pregunta.
struct Source {
    witness: Witness,
    proxy: Proxy<'static>,
}

impl Source {
    async fn shield() -> zbus::Result<Self> {
        let connection = Connection::session().await?;
        Ok(Self {
            witness: Witness::Shield,
            proxy: Proxy::new(&connection, SHIELD, SHIELD_PATH, SHIELD).await?,
        })
    }

    async fn lock() -> zbus::Result<Self> {
        let connection = Connection::system().await?;
        // Los avisos salen de la ruta verdadera, no de `auto`.
        let id = match std::env::var("XDG_SESSION_ID") {
            Ok(id) if !id.is_empty() => id,
            _ => {
                let own = Proxy::new(&connection, LOGIND, OWN_SESSION, PROPERTIES).await?;
                let id: OwnedVariant = own.call("Get", &(LOGIND_SESSION, "Id")).await?;
                String::try_from(id)?
            }
        };
        let manager = Proxy::new(
            &connection,
            LOGIND,
            LOGIND_PATH,
            "org.freedesktop.login1.Manager",
        )
        .await?;
        let path: OwnedObjectPath = manager.call("GetSession", &(id,)).await?;
        Ok(Self {
            witness: Witness::Lock,
            proxy: Proxy::new(&connection, LOGIND, path, PROPERTIES).await?,
        })
    }

    async fn ask(&self) -> Result<bool, String> {
        let answer = async {
            match self.witness {
                Witness::Shield => self.proxy.call("GetActive", &()).await,
                Witness::Lock => {
                    let hint: OwnedVariant = self
                        .proxy
                        .call("Get", &(LOGIND_SESSION, "LockedHint"))
                        .await?;
                    Ok(bool::try_from(hint)?)
                }
            }
        };
        within(REPLY, answer)
            .await?
            .map_err(|error: zbus::Error| error.to_string())
    }

    fn signal(&self) -> &'static str {
        match self.witness {
            Witness::Shield => "ActiveChanged",
            Witness::Lock => "PropertiesChanged",
        }
    }

    /// Lo que dice el aviso. `None` si hay que preguntar.
    fn read(&self, signal: &Message) -> Option<bool> {
        match self.witness {
            Witness::Shield => signal.body().deserialize().ok(),
            Witness::Lock => None,
        }
    }

    /// Cuenta cada cambio. Solo termina si ya no se puede saber.
    async fn follow(&self, shared: &Shared, ready: oneshot::Sender<()>) -> Result<(), String> {
        enum Next {
            Signal(Message),
            /// Cambió quién avisa. Dice si ya hay otro.
            Owner(bool),
        }
        let text = |error: zbus::Error| error.to_string();
        // Primero se escucha y luego se pregunta: así no se pierde un cambio entre medias.
        let signals = within(REPLY, self.proxy.receive_signal(self.signal()))
            .await?
            .map_err(text)?;
        let owners = within(REPLY, self.proxy.receive_owner_changed())
            .await?
            .map_err(text)?;
        shared.set_locked(self.witness, Some(self.ask().await?));
        let _ = ready.send(());

        let (mut signals, mut owners) = (pin!(signals), pin!(owners));
        loop {
            let next = poll_fn(|context| {
                if let Poll::Ready(owner) = owners.as_mut().poll_next(context) {
                    return Poll::Ready(owner.map(|owner| Next::Owner(owner.is_some())));
                }
                signals
                    .as_mut()
                    .poll_next(context)
                    .map(|signal| signal.map(Next::Signal))
            })
            .await
            .ok_or("se perdió la conexión con el sistema")?;
            let told = match &next {
                Next::Signal(signal) => self.read(signal),
                Next::Owner(is_running) => {
                    // El de GNOME es un ayudante que puede reiniciarse. Mientras no se
                    // sepa, no se muestra nada. Preguntar lo vuelve a arrancar.
                    if !is_running {
                        shared.set_locked(self.witness, None);
                    }
                    None
                }
            };
            let locked = match told {
                Some(locked) => locked,
                None => self.ask().await?,
            };
            shared.set_locked(self.witness, Some(locked));
        }
    }
}

async fn sources() -> Result<[Source; 2], String> {
    let text = |error: zbus::Error| error.to_string();
    Ok([
        within(REPLY, Source::lock()).await?.map_err(text)?,
        within(REPLY, Source::shield()).await?.map_err(text)?,
    ])
}

/// Si en este sistema se puede saber.
pub async fn is_known() -> bool {
    let Ok(sources) = sources().await else {
        return false;
    };
    for source in &sources {
        if source.ask().await.is_err() {
            return false;
        }
    }
    true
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
    let [lock, shield] = sources().await?;
    let (lock_ready, is_lock_ready) = oneshot::channel();
    let (shield_ready, is_shield_ready) = oneshot::channel();
    let mut lock = pin!(lock.follow(shared, lock_ready));
    let mut shield = pin!(shield.follow(shared, shield_ready));
    let mut stopped = pin!(stopped);
    let mut both_ready = pin!(async {
        let both = (is_lock_ready.await, is_shield_ready.await);
        if both == (Ok(()), Ok(())) {
            let _ = ready.send(Ok(()));
        }
        std::future::pending::<()>().await;
    });
    poll_fn(|context| {
        if stopped.as_mut().poll(context).is_ready() {
            return Poll::Ready(Ok(()));
        }
        let watchers: [Pin<&mut dyn Future<Output = _>>; 2] = [lock.as_mut(), shield.as_mut()];
        for watcher in watchers {
            if let Poll::Ready(ended) = watcher.poll(context) {
                return Poll::Ready(ended);
            }
        }
        both_ready.as_mut().poll(context).map(Ok)
    })
    .await
}
