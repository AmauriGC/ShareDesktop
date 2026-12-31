//! Mensajes y versiones del protocolo, sin dependencias de plataforma.
//!
//! Cada mensaje viaja con una cabecera de 5 bytes: tipo (`u8`) y longitud del
//! contenido (`u32`, big-endian).

mod capabilities;
mod codec;
mod error;
mod message;

pub use capabilities::{MAX_CAPABILITIES, MAX_CAPABILITY_LEN, TEST_IMAGE, shared_capabilities};
pub use codec::{HEADER_LEN, Header, MAX_VIDEO_LEN, Role, decode, encode};
pub use error::ProtocolError;
pub use message::{
    Codec, DisplayMode, FrameDone, Hello, Message, MessageKind, VideoFrame, Welcome,
};

/// Versión que habla este programa.
pub const PROTOCOL_VERSION: u16 = 3;
/// Versión más antigua con la que se entiende.
pub const MIN_PROTOCOL_VERSION: u16 = 3;
