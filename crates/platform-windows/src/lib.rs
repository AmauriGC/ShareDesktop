//! Captura de pantalla y redes en Windows. Vacío en los demás sistemas.
#![cfg(windows)]

mod capture;
mod cursor;
mod duplication;
mod network;

pub use capture::WindowsCapture;
pub use network::WindowsNetwork;
