//! Lo último que entregó el sistema. Guarda una imagen, no una cola: la siguiente
//! reemplaza a la que nadie llegó a usar.

use std::{
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sharedesktop_video::{Access, Pointer};
use tokio::sync::Notify;

use crate::cursor::Cursor;

/// Lo que puede tardar el aviso de bloqueo con contraseña después de que GNOME corte la
/// captura. Hace las dos cosas seguidas. Si llega más tarde, primero se retiró el permiso
/// y luego se bloqueó.
const LOCK_LAG: Duration = Duration::from_millis(500);
/// Lo mismo con el protector de pantalla, que avisa al terminar su animación. Medido en
/// GNOME 50.1: de 853 a 862 ms.
pub const SHIELD_LAG: Duration = Duration::from_millis(1500);

/// Copia de la pantalla, sin cursor.
pub struct Image {
    pub pixels: Vec<u8>,
    pub stride: usize,
    pub size: (u32, u32),
    /// Cuándo la entregó el sistema.
    pub captured: Instant,
    /// Lo que tardó en copiarse.
    pub copy: Duration,
    /// Desde que GNOME empezó a copiarla hasta que la entregó.
    pub waited: Option<Duration>,
}

/// Quién dice si la sesión está bloqueada. Hacen falta los dos: ninguno avisa siempre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Witness {
    /// El sistema: bloqueada con contraseña.
    Lock,
    /// El protector de pantalla de GNOME, que también puede salir sin contraseña.
    Shield,
}

/// El sistema cortó la captura y todavía no hay otra.
struct Cut {
    since: Instant,
    reason: String,
    /// Si fue por un bloqueo, cuando ya se sabe.
    by_lock: Option<bool>,
}

#[derive(Default)]
struct State {
    /// Lo último que dijo cada uno. `None` si no se sabe, y entonces no se comparte.
    lock: Option<bool>,
    shield: Option<bool>,
    /// Desde cuándo no se puede mostrar la pantalla.
    hidden: Option<Instant>,
    cut: Option<Cut>,
    /// Lo que tardó en llegar el aviso de bloqueo después del corte.
    lag: Option<Duration>,
    /// El sistema está preguntando otra vez qué pantalla compartir.
    asking: bool,
    /// Cuántas veces se volvió a pedir la captura.
    session: u64,
    ended: Option<String>,
    image: Option<Image>,
    /// Memoria para la próxima copia.
    spare: Vec<u8>,
    cursor: Cursor,
    /// Dibujo del cursor que todavía no se recogió.
    pointer: Option<Pointer>,
    /// Cuándo cambió el cursor, si todavía no se recogió.
    moved: Option<Instant>,
    delivered: u64,
}

/// Lo que cambió desde la última consulta.
pub enum News {
    Ended(String),
    /// Bloqueada o cortada. Desde cuándo.
    Hidden(Instant),
    /// La imagen nueva mide otra cosa. Sigue guardada para la próxima consulta.
    Resized((u32, u32)),
    Changed(Change),
    Nothing,
}

pub struct Change {
    pub image: Option<Image>,
    pub pointer: Option<Pointer>,
    /// Esquina del dibujo del cursor, si se ve.
    pub corner: Option<(i32, i32)>,
    /// Cuándo llegó lo más nuevo.
    pub at: Instant,
}

#[derive(Default)]
pub struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// Lo mismo para quien pide el permiso, que no puede esperar parado.
    access_changed: Notify,
}

impl State {
    /// Nadie dice que esté bloqueada, y los dos contestaron.
    fn is_unlocked(&self) -> bool {
        (self.lock, self.shield) == (Some(false), Some(false))
    }

    fn is_known_locked(&self) -> bool {
        self.lock == Some(true) || self.shield == Some(true)
    }

    fn update_hidden(&mut self) {
        if self.is_unlocked() && self.cut.is_none() {
            self.hidden = None;
        } else {
            forget_image(self);
            self.hidden.get_or_insert_with(Instant::now);
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        // Cada cambio se hace entero, así que lo que dejó un hilo caído sigue valiendo.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// La captura terminó para siempre. Cuenta el primer motivo.
    pub fn end(&self, reason: impl Into<String>) {
        let mut state = self.state();
        forget_image(&mut state);
        state.ended.get_or_insert_with(|| reason.into());
        self.changed.notify_all();
        self.access_changed.notify_one();
    }

    pub fn ended(&self) -> Option<String> {
        self.state().ended.clone()
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        state.update_hidden();
        self.changed.notify_all();
        self.access_changed.notify_one();
    }

    /// Lo que dice uno de los dos. `None` si dejó de saberse. Al bloquear se olvida la
    /// imagen en ese momento y no se acepta ninguna más.
    pub fn set_locked(&self, witness: Witness, locked: Option<bool>) {
        self.update(|state| {
            if locked == Some(true)
                && let Some(cut) = &mut state.cut
                && cut.by_lock.is_none()
            {
                let lag = cut.since.elapsed();
                let limit = match witness {
                    Witness::Lock => LOCK_LAG,
                    Witness::Shield => SHIELD_LAG,
                };
                cut.by_lock = Some(lag < limit);
                state.lag = Some(lag);
            }
            match witness {
                Witness::Lock => state.lock = locked,
                Witness::Shield => state.shield = locked,
            }
        });
    }

    /// El sistema cortó la captura número `session`: nada más que mostrar, al momento.
    /// Quien pide el permiso decide después si fue por un bloqueo.
    pub fn cut(&self, session: u64, reason: impl Into<String>) {
        self.update(|state| {
            if state.session != session || state.cut.is_some() {
                return;
            }
            state.lag = None;
            state.cut = Some(Cut {
                since: Instant::now(),
                reason: reason.into(),
                by_lock: state.is_known_locked().then_some(true),
            });
        });
    }

    pub fn session(&self) -> u64 {
        self.state().session
    }

    pub fn is_cut(&self) -> bool {
        self.state().cut.is_some()
    }

    /// Nada impide mostrar la pantalla.
    pub fn is_open(&self) -> bool {
        let state = self.state();
        state.hidden.is_none() && state.ended.is_none()
    }

    pub fn is_unlocked(&self) -> bool {
        self.state().is_unlocked()
    }

    /// Espera a que se cumpla algo del acceso. Solo puede esperar uno a la vez.
    pub async fn until(&self, is_done: impl Fn(&Self) -> bool) {
        while !is_done(self) {
            self.access_changed.notified().await;
        }
    }

    /// Si el corte fue por un bloqueo. Hay que esperar: los dos avisos pueden llegar en
    /// cualquier orden.
    pub async fn was_locked(&self) -> bool {
        let verdict = || self.state().cut.as_ref().and_then(|cut| cut.by_lock);
        let _ = tokio::time::timeout(SHIELD_LAG, self.until(|_| verdict().is_some())).await;
        verdict().unwrap_or(false)
    }

    /// Por qué se cortó.
    pub fn cut_reason(&self) -> String {
        let state = self.state();
        state
            .cut
            .as_ref()
            .map_or_else(String::new, |cut| cut.reason.clone())
    }

    /// Va a pedirse otra vez: si vuelve a fallar, hay que averiguar de nuevo por qué.
    pub fn retrying(&self) {
        self.update(|state| {
            let by_lock = state.is_known_locked().then_some(true);
            if let Some(cut) = &mut state.cut {
                cut.since = Instant::now();
                cut.by_lock = by_lock;
            }
        });
    }

    pub fn set_asking(&self, asking: bool) {
        self.update(|state| state.asking = asking);
    }

    /// Hay otra captura en lugar de la que se cortó.
    pub fn reopened(&self) {
        self.update(|state| {
            state.cut = None;
            state.asking = false;
            state.session += 1;
        });
    }

    /// Qué decirle a la persona. `None` mientras se averigua.
    pub fn access(&self) -> Option<Access> {
        let state = self.state();
        if state.is_known_locked() {
            Some(Access::Locked { lag: state.lag })
        } else if state.asking {
            Some(Access::Asking)
        } else if state.hidden.is_some() {
            None
        } else {
            Some(Access::Open)
        }
    }

    pub fn delivered(&self) -> u64 {
        self.state().delivered
    }

    /// Memoria ya usada, para no reservarla en cada imagen.
    pub fn spare(&self) -> Vec<u8> {
        std::mem::take(&mut self.state().spare)
    }

    pub fn put_cursor(&self, meta: &[u8]) {
        let mut state = self.state();
        let before = state.cursor.corner();
        let pointer = state.cursor.read(meta);
        if pointer.is_some() {
            state.pointer = pointer;
        } else if state.cursor.corner() == before {
            return;
        }
        state.moved = Some(Instant::now());
        self.changed.notify_all();
    }

    pub fn put_image(&self, image: Image) {
        let mut state = self.state();
        if state.hidden.is_some() || state.ended.is_some() {
            return;
        }
        state.delivered += 1;
        if let Some(unused) = state.image.replace(image) {
            state.spare = unused.pixels;
        }
        self.changed.notify_all();
    }

    /// Olvida la imagen guardada, pero no lo que se sabe del cursor.
    pub fn forget_image(&self) {
        forget_image(&mut self.state());
    }

    /// Espera una novedad hasta `deadline`. Con `need_image`, el cursor solo no basta.
    /// Con `skip_hidden`, espera a que se pueda mostrar. `used` es la imagen que ya no hace
    /// falta si llega otra.
    pub fn take(
        &self,
        deadline: Instant,
        expected: (u32, u32),
        need_image: bool,
        skip_hidden: bool,
        used: &mut Option<Image>,
    ) -> News {
        let mut state = self.state();
        loop {
            if let Some(reason) = &state.ended {
                return News::Ended(reason.clone());
            }
            match (state.hidden, skip_hidden) {
                (Some(since), false) => return News::Hidden(since),
                (None, true) => return News::Nothing,
                (Some(_), true) => {}
                (None, false) => {
                    if let Some(image) = &state.image
                        && image.size != expected
                    {
                        return News::Resized(image.size);
                    }
                    if state.image.is_some() || (!need_image && state.moved.is_some()) {
                        return News::Changed(change(&mut state, used));
                    }
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return state.hidden.map_or(News::Nothing, News::Hidden);
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

fn change(state: &mut State, used: &mut Option<Image>) -> Change {
    let image = state.image.take();
    let moved = state.moved.take();
    if image.is_some()
        && let Some(used) = used.take()
    {
        state.spare = used.pixels;
    }
    let at = image.as_ref().map(|image| image.captured).or(moved);
    Change {
        at: at.unwrap_or_else(Instant::now),
        image,
        pointer: state.pointer.take(),
        corner: state.cursor.corner(),
    }
}

fn forget_image(state: &mut State) {
    state.image = None;
    state.spare = Vec::new();
}
