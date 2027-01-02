//! Control del host y del receptor desde otro programa, como la interfaz.
//!
//! Con `--control`, cada programa escribe eventos por la salida estándar y recibe
//! órdenes por la entrada: una línea JSON cada una. Si la entrada se cierra, quien
//! controlaba ya no está y el programa termina.

mod controls;
mod message;
mod program;
mod reporter;

pub use controls::Controls;
pub use message::{
    Access, Command, Event, NotApplied, PairingCode, QualityChange, Role, StageTime, Status,
};
pub use program::{Ended, Launch, Program};
pub use reporter::Reporter;

/// Versión del formato de las líneas.
pub const VERSION: u32 = 1;
/// Ninguna línea válida se acerca a este tamaño.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
