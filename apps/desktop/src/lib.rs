//! Lógica de la aplicación, sin ventanas: qué está en marcha, qué se pide y qué se
//! muestra. La página solo dibuja lo que sale de aquí.

mod app;
mod photo;
mod single;
mod view;

pub use app::{App, Places, Request, Screen};
pub use single::{Reservation, reserve};
