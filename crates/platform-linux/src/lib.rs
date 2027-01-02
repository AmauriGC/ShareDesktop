//! Captura de pantalla en Linux, con el portal de escritorio y PipeWire. Vacío en los
//! demás sistemas.
//!
//! Todo lo que llega del portal y de PipeWire viene de otro proceso: se comprueba antes
//! de usarlo.
#![cfg(target_os = "linux")]

mod capture;
mod cursor;
mod format;
mod keeper;
mod lock;
mod portal;
mod shared;
mod source;
mod stream;

pub use capture::{LinuxCapture, Remember};
