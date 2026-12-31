//! Captura de pantalla en Windows. Vacío en los demás sistemas.
#![cfg(windows)]

mod capture;
mod cursor;
mod duplication;

pub use capture::WindowsCapture;
