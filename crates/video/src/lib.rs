//! Codificación y decodificación de video.

mod codec;
pub mod color;
mod error;
mod frame;
mod openh264;

pub use codec::{Decoder, Encoded, Encoder};
pub use error::VideoError;
pub use frame::{I420Frame, MAX_HEIGHT, MAX_WIDTH, MIN_SIDE, Planes, PlanesMut, check_size};
pub use openh264::{OpenH264Decoder, OpenH264Encoder};
