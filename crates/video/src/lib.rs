//! Codificación y decodificación de video.

mod codec;
pub mod color;
mod error;
mod frame;
mod openh264;
mod pointer;
mod source;

pub use codec::{Decoder, Encoded, Encoder, EncoderSettings};
pub use error::VideoError;
pub use frame::{I420Frame, MAX_HEIGHT, MAX_WIDTH, MIN_SIDE, Planes, PlanesMut, check_size};
pub use openh264::{Content, KEYFRAME_INTERVAL, OpenH264Decoder, OpenH264Encoder, default_bitrate};
pub use pointer::{Compositor, Pointer, PointerPixel};
pub use source::{
    Access, Captured, FrameSource, Kind, Screen, ScreenCapture, SourceError, Timing, Wanted,
    closest_size, video_size,
};
