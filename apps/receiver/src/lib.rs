//! Lógica del receptor: se conecta al host, decodifica el video, lo muestra y
//! mide los tiempos.

mod connect;
mod decode;
mod done;
mod icon;
mod latest;
mod scale;
mod sequence;
mod session;
mod stats;
mod window;

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::atomic::AtomicBool,
    time::Duration,
};

use sharedesktop_control::{Controls, Reporter};
use sharedesktop_protocol::DisplayMode;
use sharedesktop_security::Store;
use sharedesktop_transport::{DEFAULT_PORT, TransportError};

pub use connect::pair;
pub use scale::Scaler;
pub use stats::{Counters, Stage, StageTimes, Summary};
pub use window::run_windowed;

/// Host de este mismo equipo.
pub const LOCAL_HOST: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), DEFAULT_PORT);

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Tiempo antes de despedirse. Sin valor, sigue hasta que el host termine.
    pub duration: Option<Duration>,
    /// La ventana ocupa toda la pantalla al abrirse.
    pub fullscreen: bool,
    /// Lo que mide la pantalla de aquí. Sin valor, lo dice el sistema.
    pub screen: Option<(u16, u16)>,
    /// Adónde van los mensajes.
    pub reporter: Reporter,
    /// Órdenes de quien controla el programa.
    pub controls: Controls,
}

impl Options {
    fn screen_or(&self, detected: DisplayMode) -> DisplayMode {
        let (width, height) = self.screen.unwrap_or((detected.width, detected.height));
        DisplayMode {
            width,
            height,
            ..detected
        }
    }
}

/// Recibe y decodifica sin abrir ventana. Sirve para pruebas y mediciones.
pub fn run(addr: SocketAddr, store: &Store, options: &Options) -> Result<Summary, TransportError> {
    let stop = AtomicBool::new(false);
    let stats = Default::default();
    let screen = options.screen_or(session::UNKNOWN_SCREEN);
    session::run_session(addr, store, options, screen, &stats, &stop, |_, _| None)
}
