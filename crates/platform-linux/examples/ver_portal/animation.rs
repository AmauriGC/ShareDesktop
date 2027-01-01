//! Ventana que se mueve sola, para medir la captura sin depender de la mano.
//!
//! Va en otro proceso: la ventana exige el hilo principal. Escribe un byte por cuadro dibujado.

use std::io::{Read, Write};
use std::num::NonZeroU32;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use pipewire::spa::utils::Rectangle;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Fullscreen, Window, WindowId};

use crate::stream::Shape;

type Failure = Box<dyn std::error::Error>;

/// Si nadie la cierra, se cierra sola.
const LIFETIME: Duration = Duration::from_secs(60);

/// La animación, vista desde quien mide.
pub struct Animation {
    child: Child,
    drawn: Arc<AtomicU32>,
}

impl Animation {
    pub fn start(shape: Shape) -> std::io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(match shape {
                Shape::Copy => "--animar-copiar",
                Shape::New => "--animar-nueva",
            })
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let drawn = Arc::new(AtomicU32::new(0));
        if let Some(mut output) = child.stdout.take() {
            let drawn = drawn.clone();
            // Termina cuando la ventana se cierra.
            std::thread::spawn(move || {
                let mut bytes = [0; 64];
                while let Ok(count @ 1..) = output.read(&mut bytes) {
                    drawn.fetch_add(u32::try_from(count).unwrap_or(0), Ordering::Relaxed);
                }
            });
        }
        Ok(Self { child, drawn })
    }

    pub fn drawn(&self) -> u32 {
        self.drawn.load(Ordering::Relaxed)
    }
}

impl Drop for Animation {
    fn drop(&mut self) {
        // Solo fallan si ya había terminado.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Muestra la ventana. Con un tamaño, a pantalla completa en la pantalla que lo tenga.
pub fn run(screen: Option<Rectangle>) -> Result<(), Failure> {
    let event_loop = EventLoop::new()?;
    let mut player = Player {
        screen: screen.map(|size| PhysicalSize::new(size.width, size.height)),
        view: None,
        start: Instant::now(),
        frame: 0,
        failure: None,
    };
    event_loop.run_app(&mut player)?;
    player.failure.map_or(Ok(()), Err)
}

struct View {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct Player {
    screen: Option<PhysicalSize<u32>>,
    view: Option<View>,
    start: Instant,
    frame: u32,
    failure: Option<Failure>,
}

impl Player {
    fn open(&self, event_loop: &ActiveEventLoop) -> Result<View, Failure> {
        let mut attributes = Window::default_attributes()
            .with_title("Animación de prueba")
            .with_inner_size(LogicalSize::new(800, 450));
        if let Some(size) = self.screen {
            let monitor = event_loop
                .available_monitors()
                .find(|monitor| monitor.size() == size)
                .ok_or("no se encontró la pantalla nueva")?;
            attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(Some(monitor))));
        }
        let window = Rc::new(event_loop.create_window(attributes)?);
        let context = Context::new(window.clone())?;
        let surface = Surface::new(&context, window.clone())?;
        window.request_redraw();
        Ok(View { window, surface })
    }

    /// Una barra blanca que avanza en cada cuadro.
    fn draw(&mut self) -> Result<(), Failure> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };
        let size = view.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        view.surface.resize(width, height)?;
        let mut buffer = view.surface.buffer_mut()?;
        buffer.fill(0x0020_2830);
        let bar = (size.width / 10).max(1);
        let left = (self.frame.wrapping_mul(8) % size.width) as usize;
        let right = (left + bar as usize).min(size.width as usize);
        for row in buffer.chunks_exact_mut(size.width as usize) {
            row[left..right].fill(0x00ff_ffff);
        }
        // El siguiente se dibuja cuando GNOME muestre este.
        view.window.pre_present_notify();
        buffer.present()?;
        view.window.request_redraw();
        self.frame = self.frame.wrapping_add(1);
        // Falla si quien mide ya no está: entonces se cierra.
        let mut output = std::io::stdout();
        output.write_all(b".")?;
        output.flush()?;
        Ok(())
    }
}

impl ApplicationHandler for Player {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(event_loop) {
            Ok(view) => self.view = Some(view),
            Err(error) => {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.failure = Some(error);
                    event_loop.exit();
                } else if self.start.elapsed() > LIFETIME {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}
