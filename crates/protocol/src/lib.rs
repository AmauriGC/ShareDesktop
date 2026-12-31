//! Mensajes y versiones del protocolo, sin dependencias de plataforma.
//!
//! Cada mensaje viaja con una cabecera de 5 bytes: tipo (`u8`) y longitud del
//! contenido (`u32`, big-endian).

mod codec;
mod error;
mod message;

pub use codec::{HEADER_LEN, Header, MAX_CONTROL_LEN, MAX_VIDEO_LEN, decode, encode};
pub use error::ProtocolError;
pub use message::{Codec, DisplayMode, Hello, Message, MessageKind, VideoFrame, Welcome};

/// Versión que habla este programa.
pub const PROTOCOL_VERSION: u16 = 2;
