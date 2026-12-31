//! Captura de pantalla, codificación por GPU y redes en Windows. Vacío en los demás sistemas.
#![cfg(windows)]

mod capture;
mod cursor;
mod duplication;
mod encoder;
mod media;
mod network;
mod sps;

pub use capture::WindowsCapture;
pub use encoder::HardwareEncoder;
pub use network::WindowsNetwork;
