//! Lo último que entregó el sistema. Guarda una imagen, no una cola: la siguiente
//! reemplaza a la que nadie llegó a usar.

use std::{
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use sharedesktop_video::Pointer;

use crate::cursor::Cursor;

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

#[derive(Default)]
struct State {
    locked: Option<Instant>,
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
    /// Desde cuándo.
    Locked(Instant),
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
    }

    pub fn ended(&self) -> Option<String> {
        self.state().ended.clone()
    }

    /// Al bloquear se olvida la imagen en ese momento y no se acepta ninguna más.
    pub fn set_locked(&self, locked: bool) {
        let mut state = self.state();
        if locked {
            forget_image(&mut state);
            state.locked.get_or_insert_with(Instant::now);
        } else {
            state.locked = None;
        }
        self.changed.notify_all();
    }

    pub fn is_locked(&self) -> bool {
        self.state().locked.is_some()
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
        if state.locked.is_some() || state.ended.is_some() {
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
    /// Con `skip_locked`, espera a que se desbloquee. `used` es la imagen que ya no hace
    /// falta si llega otra.
    pub fn take(
        &self,
        deadline: Instant,
        expected: (u32, u32),
        need_image: bool,
        skip_locked: bool,
        used: &mut Option<Image>,
    ) -> News {
        let mut state = self.state();
        loop {
            if let Some(reason) = &state.ended {
                return News::Ended(reason.clone());
            }
            match (state.locked, skip_locked) {
                (Some(since), false) => return News::Locked(since),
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
                return state.locked.map_or(News::Nothing, News::Locked);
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
