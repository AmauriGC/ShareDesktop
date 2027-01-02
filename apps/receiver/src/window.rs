use std::{
    net::SocketAddr,
    num::NonZeroU32,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};

use sharedesktop_protocol::DisplayMode;
use sharedesktop_security::Store;
use sharedesktop_transport::TransportError;
use softbuffer::{Context, Surface};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{Key, NamedKey},
    monitor::MonitorHandle,
    window::{Fullscreen, Window, WindowId},
};

use crate::{
    Options,
    decode::Output,
    done::Confirmations,
    icon,
    latest::{Image, Latest},
    scale::Scaler,
    session::{Session, UNKNOWN_SCREEN, run_session},
    stats::{SharedWindow, Stage, Summary},
};

/// Avisos de la sesión, que va en otro hilo, para la ventana.
#[derive(Debug)]
enum Event {
    Connected(Session, Confirmations),
    NewImage,
    Ended,
}

/// Muestra el video en una ventana. Debe llamarse desde el hilo principal.
pub fn run_windowed(
    addr: SocketAddr,
    store: &Store,
    options: &Options,
) -> Result<Summary, TransportError> {
    let event_loop = EventLoop::<Event>::with_user_event()
        .build()
        .map_err(internal)?;
    let stop = Arc::new(AtomicBool::new(false));
    let latest = Arc::new(Latest::default());
    let stats = SharedWindow::default();

    // La pantalla solo se puede consultar con el bucle en marcha, y el host necesita su
    // tamaño al saludar: la sesión espera a saberlo.
    let (found_screen, screen) = mpsc::channel();
    let session = {
        let proxy = event_loop.create_proxy();
        let (stop, latest, stats) = (Arc::clone(&stop), Arc::clone(&latest), stats.clone());
        let (store, options) = (store.clone(), options.clone());
        std::thread::Builder::new()
            .name("sesion".into())
            .spawn(move || {
                let screen = options.screen_or(screen.recv().unwrap_or(UNKNOWN_SCREEN));
                let result = run_session(
                    addr,
                    &store,
                    &options,
                    screen,
                    &stats,
                    &stop,
                    |session, confirmations| {
                        send(&proxy, Event::Connected(session, confirmations.clone()));
                        let proxy = proxy.clone();
                        Some(Output {
                            latest,
                            notify: Box::new(move || send(&proxy, Event::NewImage)),
                        })
                    },
                );
                send(&proxy, Event::Ended);
                result
            })?
    };

    let mut app = App {
        found_screen: Some(found_screen),
        latest,
        stats,
        view: None,
        error: None,
        options: options.clone(),
    };
    let result = event_loop.run_app(&mut app);
    // La ventana desaparece ya, sin esperar a que la sesión se despida.
    app.view = None;
    app.found_screen = None;
    stop.store(true, Ordering::Relaxed);
    let summary = session
        .join()
        .map_err(|_| internal("la sesión terminó por un fallo interno"))?;
    if let Some(error) = app.error {
        return Err(TransportError::Internal(error));
    }
    result.map_err(internal)?;
    summary
}

fn internal(error: impl std::fmt::Display) -> TransportError {
    TransportError::Internal(format!("error de la ventana: {error}"))
}

/// Si el bucle ya terminó, no queda nadie a quien avisar.
fn send(proxy: &EventLoopProxy<Event>, event: Event) {
    let _ = proxy.send_event(event);
}

struct App {
    /// Para decirle a la sesión cómo es la pantalla, una sola vez.
    found_screen: Option<mpsc::Sender<DisplayMode>>,
    latest: Arc<Latest>,
    stats: SharedWindow,
    view: Option<View>,
    error: Option<String>,
    options: Options,
}

struct View {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
    scaler: Scaler,
    /// Imagen en pantalla, para volver a dibujarla al cambiar el tamaño.
    image: Option<Image>,
    confirmations: Confirmations,
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(found_screen) = self.found_screen.take() {
            // Si falla es que la sesión ya terminó.
            let _ = found_screen.send(screen(event_loop));
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Connected(session, confirmations) => {
                match View::new(event_loop, session, confirmations, &self.options) {
                    Ok(view) => {
                        view.window.request_redraw();
                        self.view = Some(view);
                    }
                    Err(error) => self.fail(event_loop, &*error),
                }
            }
            Event::NewImage => {
                if let Some(view) = &self.view {
                    view.window.request_redraw();
                }
            }
            Event::Ended => event_loop.exit(),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(view) = &mut self.view else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(key),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => match key {
                NamedKey::Escape => event_loop.exit(),
                NamedKey::F11 => view.toggle_fullscreen(),
                _ => {}
            },
            WindowEvent::Resized(_) => view.window.request_redraw(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = view.draw(&self.latest, &self.stats) {
                    self.fail(event_loop, &error);
                }
            }
            _ => {}
        }
    }
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: &dyn std::error::Error) {
        self.error = Some(format!("error de la ventana: {error}"));
        event_loop.exit();
    }
}

impl View {
    fn new(
        event_loop: &ActiveEventLoop,
        Session {
            name,
            is_test_image,
            mode,
            same_computer,
        }: Session,
        confirmations: Confirmations,
        options: &Options,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let screen = monitor(event_loop).map(|monitor| monitor.size());
        // En píxeles físicos: el escalado de Windows agrandaría la imagen.
        let size = initial_size((mode.width.into(), mode.height.into()), screen);
        let attributes = Window::default_attributes()
            .with_title(title(&name, is_test_image))
            .with_inner_size(size)
            .with_fullscreen(options.fullscreen.then_some(Fullscreen::Borderless(None)))
            // Si no, la pantalla capturada mostraría la propia ventana y se repetiría
            // sin fin. Con otro equipo no hace falta, e impediría tomar capturas de la
            // ventana. En Linux no tiene efecto.
            .with_content_protected(same_computer);
        let window = Rc::new(event_loop.create_window(icon::apply(attributes))?);
        let context = Context::new(Rc::clone(&window))?;
        let surface = Surface::new(&context, Rc::clone(&window))?;
        let actual = window.inner_size();
        options.reporter.console(&format!(
            "Ventana de {}x{} píxeles físicos, escala {}",
            actual.width,
            actual.height,
            window.scale_factor()
        ));
        Ok(Self {
            window,
            surface,
            scaler: Scaler::default(),
            image: None,
            confirmations,
        })
    }

    fn toggle_fullscreen(&self) {
        let next = match self.window.fullscreen() {
            Some(_) => None,
            None => Some(Fullscreen::Borderless(None)),
        };
        self.window.set_fullscreen(next);
    }

    fn draw(
        &mut self,
        latest: &Latest,
        stats: &SharedWindow,
    ) -> Result<(), softbuffer::SoftBufferError> {
        let size = self.window.inner_size();
        // Minimizada no hay nada que dibujar; la decodificación sigue.
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let new_image = latest.take();
        let is_new = new_image.is_some();
        if let Some(image) = new_image
            && let Some(old) = self.image.replace(image)
        {
            latest.recycle(old);
        }

        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        let start = Instant::now();
        match &self.image {
            Some(image) => self.scaler.render(
                &image.frame,
                &mut buffer,
                (size.width as usize, size.height as usize),
            ),
            None => buffer.fill(0),
        }
        let converted = Instant::now();
        buffer.present()?;

        // Volver a dibujar la misma imagen no cuenta como cuadro.
        if let (true, Some(image)) = (is_new, &self.image) {
            let received = image.received.unwrap_or(start);
            self.confirmations.done(image.sequence, true, received);
            let micros = |from: Instant, to: Instant| {
                u64::try_from((to - from).as_micros()).unwrap_or(u64::MAX)
            };
            let mut stats = stats.lock();
            stats.record(Stage::Convert, micros(start, converted));
            stats.record(Stage::Draw, micros(converted, Instant::now()));
            stats.record(Stage::Receiver, micros(received, Instant::now()));
        }
        Ok(())
    }
}

/// La pantalla donde se abrirá la ventana.
fn monitor(event_loop: &ActiveEventLoop) -> Option<MonitorHandle> {
    event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next())
}

/// Cómo es, en píxeles físicos.
fn screen(event_loop: &ActiveEventLoop) -> DisplayMode {
    monitor(event_loop).map_or(UNKNOWN_SCREEN, |monitor| {
        display_mode(monitor.size(), monitor.refresh_rate_millihertz())
    })
}

fn display_mode(size: PhysicalSize<u32>, refresh_mhz: Option<u32>) -> DisplayMode {
    let side = |side: u32| u16::try_from(side).ok().filter(|&side| side > 0);
    let (Some(width), Some(height)) = (side(size.width), side(size.height)) else {
        return UNKNOWN_SCREEN;
    };
    // Una de 59,94 Hz cuenta como de 60: así no se pierde un cuadro de vez en cuando.
    let refresh_mhz = refresh_mhz
        .map(|mhz| mhz.saturating_add(500) / 1000 * 1000)
        .filter(|mhz| (1_000..=1_000_000).contains(mhz));
    DisplayMode {
        width,
        height,
        refresh_mhz: refresh_mhz.unwrap_or(UNKNOWN_SCREEN.refresh_mhz),
    }
}

/// El nombre viene del otro equipo: se acorta y se le quita lo que no se puede mostrar.
fn title(name: &str, is_test_image: bool) -> String {
    const MAX_CHARS: usize = 60;
    let what = if is_test_image {
        "Imagen de prueba"
    } else {
        "Pantalla"
    };
    let name: String = name
        .chars()
        .filter(|letter| !letter.is_control())
        .take(MAX_CHARS)
        .collect();
    match name.trim() {
        "" => format!("{what} de otro equipo"),
        name => format!("{what} de {name}"),
    }
}

/// Tamaño del video, o el mayor con su proporción que quepa con holgura.
fn initial_size(video: (u32, u32), screen: Option<PhysicalSize<u32>>) -> PhysicalSize<u32> {
    let (width, height) = video;
    let Some(screen) = screen.filter(|screen| screen.width > 0 && screen.height > 0) else {
        return PhysicalSize::new(width, height);
    };
    // Deja sitio para la barra de título y la de tareas. Una ventana del tamaño de la
    // pantalla se sale por abajo.
    let available = (
        screen.width as usize * 9 / 10,
        screen.height as usize * 85 / 100,
    );
    if width as usize <= available.0 && height as usize <= available.1 {
        return PhysicalSize::new(width, height);
    }
    let area = crate::scale::fit((width as usize, height as usize), available);
    PhysicalSize::new(area.width.max(1) as u32, area.height.max(1) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_titulo_dice_que_se_ve_y_de_quien() {
        assert_eq!(title("SALA", false), "Pantalla de SALA");
        assert_eq!(title("SALA", true), "Imagen de prueba de SALA");
        assert_eq!(title(" \n\0", false), "Pantalla de otro equipo");
        assert_eq!(title("a\u{1b}b\0", false), "Pantalla de ab");
        assert_eq!(title(&"ñ".repeat(200), false).chars().count(), 72);
    }

    #[test]
    fn lo_que_se_dice_de_la_pantalla() {
        let mode = |width, height, mhz| {
            let mode = display_mode(PhysicalSize::new(width, height), mhz);
            (mode.width, mode.height, mode.refresh_mhz)
        };
        assert_eq!(mode(1366, 768, Some(59_940)), (1366, 768, 60_000));
        assert_eq!(mode(2560, 1600, Some(144_003)), (2560, 1600, 144_000));
        assert_eq!(mode(1280, 720, None), (1280, 720, 60_000));
        assert_eq!(mode(1280, 720, Some(0)), (1280, 720, 60_000));
        assert_eq!(mode(1280, 720, Some(u32::MAX)), (1280, 720, 60_000));
        assert_eq!(mode(0, 720, Some(60_000)), (1920, 1080, 60_000));
        assert_eq!(mode(70_000, 720, None), (1920, 1080, 60_000));
    }

    #[test]
    fn tamano_inicial() {
        let screen = |width, height| Some(PhysicalSize::new(width, height));
        let video = (1920, 1080);
        assert_eq!(initial_size(video, None), PhysicalSize::new(1920, 1080));
        assert_eq!(
            initial_size(video, screen(2560, 1600)),
            PhysicalSize::new(1920, 1080)
        );
        let reduced = initial_size(video, screen(1366, 768));
        assert!(reduced.width <= 1229 && reduced.height <= 652);
        assert!((reduced.width * 9 / 16).abs_diff(reduced.height) <= 1);
        // Del mismo tamaño que la pantalla tampoco cabe.
        assert!(initial_size(video, screen(1920, 1080)).height <= 918);
        assert_eq!(initial_size(video, screen(0, 0)).width, 1920);
    }
}
