use std::{
    any::Any,
    mem::discriminant,
    sync::Arc,
    time::{Duration, Instant},
};

use sharedesktop_video::{
    Access, Captured, Compositor, FrameSource, I420Frame, Pointer, SourceError, Timing,
    color::BgraView, video_size,
};

use crate::{
    lock::LockWatch,
    portal::Portal,
    shared::{Change, Image, News, Shared},
    stream::Capture,
};

/// Lo que se espera a la primera imagen al empezar.
const FIRST_IMAGE: Duration = Duration::from_secs(10);
/// Lo mismo al reanudar, con un receptor esperando.
const RESUME: Duration = Duration::from_secs(2);

/// Una captura en marcha. Solo importa que termina al soltarla.
type Running = Box<dyn Any>;

/// De dónde salen las capturas. Las pruebas ponen aquí otra.
pub trait Connect {
    fn connect(&self, shared: &Arc<Shared>) -> Result<Running, String>;
}

impl Connect for Portal {
    fn connect(&self, shared: &Arc<Shared>) -> Result<Running, String> {
        let capture = Capture::start(self.remote()?, shared.clone())?;
        Ok(Box::new(capture))
    }
}

/// La pantalla elegida en el portal.
///
/// Solo recibe imágenes con un receptor conectado y la sesión desbloqueada: el resto del
/// tiempo la captura está cerrada, aunque el permiso siga en vigor. Al volver a abrirla,
/// GNOME entrega la pantalla completa. Quien conserva el permiso es `Keeper`.
pub struct PortalSource {
    // Se sueltan en este orden: primero la captura y luego el permiso.
    capture: Option<Running>,
    /// De qué captura es la que está en marcha.
    session: u64,
    connect: Box<dyn Connect>,
    _lock: Option<LockWatch>,
    shared: Arc<Shared>,
    /// Lo que mide la pantalla, sin recortar.
    screen_size: (u32, u32),
    size: (usize, usize),
    compositor: Compositor,
    pointer: Option<Pointer>,
    /// La última imagen sin cursor, para borrarlo al moverse.
    screen: Option<Image>,
    /// Ya se avisó de que no se puede mostrar.
    told_hidden: bool,
    /// Lo último que se contó a la persona.
    told_access: Access,
}

impl PortalSource {
    /// Recibe una imagen para saber su tamaño y no la conserva.
    pub fn open(
        shared: Arc<Shared>,
        connect: Box<dyn Connect>,
        lock: Option<LockWatch>,
    ) -> Result<Self, SourceError> {
        let capture = connect.connect(&shared).map_err(SourceError::Failed)?;
        let deadline = Instant::now() + FIRST_IMAGE;
        let screen_size = match shared.take(deadline, (0, 0), true, false, &mut None) {
            News::Resized(size) => size,
            News::Ended(reason) => return Err(SourceError::Ended(reason)),
            News::Hidden(_) => {
                let reason = "el sistema cortó la captura al empezar o la sesión está bloqueada";
                return Err(SourceError::Failed(reason.into()));
            }
            News::Changed(_) | News::Nothing => {
                return Err(SourceError::Failed("no llegó ninguna imagen".into()));
            }
        };
        drop(capture);
        shared.forget_image();
        let size = video_size(screen_size.0 as usize, screen_size.1 as usize)?;
        Ok(Self {
            capture: None,
            session: shared.session(),
            connect,
            _lock: lock,
            shared,
            screen_size,
            size,
            compositor: Compositor::new(size.0, size.1)?,
            pointer: None,
            screen: None,
            told_hidden: false,
            told_access: Access::Open,
        })
    }

    fn resize(&mut self, screen_size: (u32, u32)) -> Result<(), SourceError> {
        self.screen = None;
        self.size = video_size(screen_size.0 as usize, screen_size.1 as usize)?;
        self.screen_size = screen_size;
        self.compositor = Compositor::new(self.size.0, self.size.1)?;
        if let Some(pointer) = &self.pointer {
            self.compositor.set_pointer(pointer.clone());
        }
        Ok(())
    }

    fn draw(&mut self, change: Change) -> Captured {
        let begin = Instant::now();
        if let Some(pointer) = change.pointer {
            self.compositor.set_pointer(pointer.clone());
            self.pointer = Some(pointer);
        }
        self.compositor.set_position(change.corner);
        let is_new = change.image.is_some();
        if is_new {
            self.screen = change.image;
        }
        let Some(screen) = &self.screen else {
            return Captured::Unchanged;
        };
        let (width, height) = screen.size;
        let Some(view) = BgraView::new(
            &screen.pixels,
            screen.stride,
            width as usize,
            height as usize,
        ) else {
            return Captured::Unchanged;
        };
        if is_new {
            self.compositor.draw_screen(&view);
        } else if !self.compositor.move_pointer(&view) {
            return Captured::Unchanged;
        }
        Captured::New(Timing {
            captured: change.at,
            capture: if is_new { screen.copy } else { Duration::ZERO },
            convert: begin.elapsed(),
            waited: screen.waited.filter(|_| is_new),
        })
    }
}

impl FrameSource for PortalSource {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn next(&mut self, _tick: u64, timeout: Duration) -> Result<Captured, SourceError> {
        let mut deadline = Instant::now() + timeout;
        if self.told_hidden {
            match self
                .shared
                .take(deadline, self.screen_size, true, true, &mut None)
            {
                News::Ended(reason) => return Err(SourceError::Ended(reason)),
                News::Hidden(since) => return Ok(Captured::Hidden(since)),
                _ => self.told_hidden = false,
            }
        }
        let session = self.shared.session();
        if self.session != session {
            // La que se cortó ya no recibe nada.
            self.discard();
            self.session = session;
        }
        if self.capture.is_none() && self.shared.is_open() {
            match self.connect.connect(&self.shared) {
                Ok(capture) => self.capture = Some(capture),
                // También ocurre si se bloquea justo ahora. Lo averigua quien conserva el
                // permiso.
                Err(reason) => self.shared.cut(session, reason),
            }
            deadline = deadline.max(Instant::now() + RESUME);
        }
        let need_image = self.screen.is_none();
        match self.shared.take(
            deadline,
            self.screen_size,
            need_image,
            false,
            &mut self.screen,
        ) {
            News::Ended(reason) => Err(SourceError::Ended(reason)),
            News::Hidden(since) => {
                self.discard();
                self.told_hidden = true;
                Ok(Captured::Hidden(since))
            }
            News::Resized(size) => {
                self.resize(size)?;
                Ok(Captured::SizeChanged)
            }
            News::Changed(change) => Ok(self.draw(change)),
            News::Nothing if need_image => Ok(Captured::Unavailable),
            News::Nothing => Ok(Captured::Unchanged),
        }
    }

    fn image(&self) -> Option<&I420Frame> {
        self.screen.is_some().then(|| self.compositor.image())
    }

    /// También cierra la captura: así no llega ninguna imagen hasta que haga falta.
    fn discard(&mut self) {
        self.capture = None;
        self.shared.forget_image();
        self.screen = None;
        self.compositor.clear();
    }

    fn ended(&mut self) -> Option<SourceError> {
        self.shared.ended().map(SourceError::Ended)
    }

    fn access_changed(&mut self) -> Option<Access> {
        let access = self.shared.access()?;
        let has_changed = discriminant(&access) != discriminant(&self.told_access);
        self.told_access = access;
        has_changed.then_some(access)
    }

    fn delivered(&self) -> Option<u64> {
        Some(self.shared.delivered())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    use super::*;
    use crate::shared::Witness;

    const SIZE: (u32, u32) = (64, 64);
    const SOON: Duration = Duration::from_millis(200);

    /// Como GNOME: al conectarse entrega la pantalla completa.
    struct Fake {
        size: (u32, u32),
        running: Arc<AtomicUsize>,
    }

    struct Guard(Arc<AtomicUsize>);

    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Connect for Fake {
        fn connect(&self, shared: &Arc<Shared>) -> Result<Running, String> {
            self.running.fetch_add(1, Ordering::SeqCst);
            shared.put_image(gray(100, self.size));
            Ok(Box::new(Guard(self.running.clone())))
        }
    }

    fn gray(level: u8, size: (u32, u32)) -> Image {
        let stride = size.0 as usize * 4;
        Image {
            pixels: vec![level; stride * size.1 as usize],
            stride,
            size,
            captured: Instant::now(),
            copy: Duration::from_micros(1),
            waited: None,
        }
    }

    fn open() -> (PortalSource, Arc<Shared>, Arc<AtomicUsize>) {
        let shared = Arc::new(Shared::default());
        shared.set_locked(Witness::Lock, Some(false));
        shared.set_locked(Witness::Shield, Some(false));
        let running = Arc::new(AtomicUsize::new(0));
        let fake = Fake {
            size: SIZE,
            running: running.clone(),
        };
        let source = PortalSource::open(shared.clone(), Box::new(fake), None).unwrap();
        (source, shared, running)
    }

    fn is_new(captured: Result<Captured, SourceError>) -> bool {
        matches!(captured, Ok(Captured::New(_)))
    }

    #[test]
    fn sin_receptor_no_hay_captura_ni_imagen() {
        let (mut source, shared, running) = open();
        assert_eq!(source.size(), (64, 64));
        assert_eq!(running.load(Ordering::SeqCst), 0);
        assert!(source.image().is_none());

        assert!(is_new(source.next(0, Duration::ZERO)));
        assert_eq!(running.load(Ordering::SeqCst), 1);
        assert!(source.image().is_some());
        // Una que llegó y nadie usó tampoco debe quedar.
        shared.put_image(gray(50, SIZE));
        source.discard();
        assert_eq!(running.load(Ordering::SeqCst), 0);
        assert!(source.image().is_none());
        let pending = shared.take(Instant::now(), SIZE, true, false, &mut None);
        assert!(matches!(pending, News::Nothing));
        assert!(is_new(source.next(0, Duration::ZERO)));
    }

    #[test]
    fn al_bloquear_avisa_al_momento_y_no_vuelve_hasta_desbloquear() {
        let (mut source, shared, running) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        let other = shared.clone();
        let locking = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            other.set_locked(Witness::Lock, Some(true));
        });
        let start = Instant::now();
        let captured = source.next(0, Duration::from_secs(5)).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        assert!(start.elapsed() < Duration::from_secs(1));
        locking.join().unwrap();
        assert!(source.image().is_none());
        assert_eq!(running.load(Ordering::SeqCst), 0);

        // La pantalla de bloqueo no entra, y no se abre otra captura para verla.
        shared.put_image(gray(200, SIZE));
        let captured = source.next(0, SOON).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        assert_eq!(running.load(Ordering::SeqCst), 0);
        assert!(source.image().is_none());

        shared.set_locked(Witness::Lock, Some(false));
        assert!(is_new(source.next(0, SOON)));
        assert!(source.image().is_some());
    }

    #[test]
    fn un_corte_oculta_al_momento_y_despues_se_reanuda() {
        let (mut source, shared, running) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        shared.cut(0, "cortada");
        // Antes de saber por qué: nada que mostrar, y nada que contar todavía.
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        assert!(source.image().is_none() && source.ended().is_none());
        assert_eq!(running.load(Ordering::SeqCst), 0);
        assert_eq!(source.access_changed(), None);

        shared.set_locked(Witness::Lock, Some(true));
        let access = source.access_changed();
        assert!(
            matches!(access, Some(Access::Locked { lag: Some(_) })),
            "{access:?}"
        );
        assert_eq!(source.access_changed(), None);
        // Desbloqueada pero sin captura todavía.
        shared.set_locked(Witness::Lock, Some(false));
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        assert_eq!(source.access_changed(), None);
        assert_eq!(running.load(Ordering::SeqCst), 0);

        shared.reopened();
        assert!(is_new(source.next(0, SOON)));
        assert_eq!(source.access_changed(), Some(Access::Open));
    }

    #[test]
    fn si_todo_ocurre_entre_dos_consultas_no_usa_la_captura_vieja() {
        let (mut source, shared, running) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        shared.cut(0, "cortada");
        shared.reopened();
        shared.cut(0, "atrasada");
        assert!(is_new(source.next(0, SOON)));
        assert_eq!(running.load(Ordering::SeqCst), 1);
        assert_eq!(source.session, 1);
    }

    #[test]
    fn mientras_no_se_sepa_si_esta_bloqueada_no_muestra_nada() {
        let (mut source, shared, _) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        shared.set_locked(Witness::Shield, None);
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        // No saberlo no cuenta como bloqueo.
        shared.cut(0, "cortada");
        assert_eq!(source.access_changed(), None);
    }

    #[test]
    fn conectarse_con_la_sesion_bloqueada_no_abre_la_captura() {
        let (mut source, shared, running) = open();
        shared.set_locked(Witness::Lock, Some(true));
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::Hidden(_)), "{captured:?}");
        assert_eq!(running.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn usa_solo_la_imagen_mas_nueva_y_cuenta_todas() {
        let (mut source, shared, _) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        let before = source.delivered().unwrap();
        for level in [10, 20, 255] {
            shared.put_image(gray(level, SIZE));
        }
        assert!(is_new(source.next(0, Duration::ZERO)));
        assert_eq!(source.image().unwrap().planes().y[0], 235);
        assert_eq!(source.delivered(), Some(before + 3));
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::Unchanged), "{captured:?}");
    }

    #[test]
    fn el_cursor_se_mueve_sin_imagen_nueva_y_su_dibujo_sobrevive_al_reconectar() {
        let (mut source, shared, _) = open();
        // Un cuadrado blanco de 2x2 en (10, 10).
        let fields = [1, 0, 10, 10, 0, 0, 28, RGBA, 2, 2, 8, 20];
        let mut meta = to_bytes(&fields);
        meta.extend([255; 16]);
        shared.put_cursor(&meta);
        let luma =
            |source: &PortalSource, x: usize| source.image().unwrap().planes().y[10 * 64 + x];
        assert!(is_new(source.next(0, Duration::ZERO)));
        assert_eq!(luma(&source, 10), 235);

        shared.put_cursor(&to_bytes(&[1, 0, 20, 10, 0, 0, 0]));
        assert!(is_new(source.next(0, Duration::ZERO)));
        assert!(luma(&source, 10) < 200 && luma(&source, 20) == 235);

        source.discard();
        assert!(is_new(source.next(0, Duration::ZERO)));
        assert_eq!(luma(&source, 20), 235);
    }

    const RGBA: i32 = pipewire::spa::sys::SPA_VIDEO_FORMAT_RGBA.cast_signed();

    fn to_bytes(fields: &[i32]) -> Vec<u8> {
        fields
            .iter()
            .flat_map(|field| field.to_ne_bytes())
            .collect()
    }

    #[test]
    fn al_cambiar_de_tamano_avisa_y_luego_entrega_la_imagen() {
        let (mut source, shared, _) = open();
        assert!(is_new(source.next(0, Duration::ZERO)));
        shared.put_image(gray(9, (129, 65)));
        let captured = source.next(0, Duration::ZERO).unwrap();
        assert!(matches!(captured, Captured::SizeChanged), "{captured:?}");
        assert_eq!(source.size(), (128, 64));
        assert!(is_new(source.next(0, Duration::ZERO)));
        // Una que no se puede enviar se dice, sin dar por terminado el permiso.
        shared.put_image(gray(9, (64, 4000)));
        let error = source.next(0, Duration::ZERO).unwrap_err();
        assert!(matches!(error, SourceError::Unsupported(_)), "{error:?}");
        assert!(source.ended().is_none());
    }

    #[test]
    fn retirar_el_permiso_termina_aunque_no_haya_receptor() {
        let (mut source, shared, _) = open();
        shared.end("se retiró el permiso");
        shared.end("PipeWire falló");
        for error in [
            source.ended().unwrap(),
            source.next(0, Duration::ZERO).unwrap_err(),
        ] {
            assert_eq!(error, SourceError::Ended("se retiró el permiso".into()));
        }
        assert!(source.image().is_none());
    }
}
