use serde::{Deserialize, Serialize};

use crate::ProtocolError;

const MAX_DIMENSION: u16 = 16_384;
const MIN_REFRESH_MHZ: u32 = 1_000;
const MAX_REFRESH_MHZ: u32 = 1_000_000;

/// Resolución y frecuencia de una pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u16,
    pub height: u16,
    /// Frecuencia en milihercios: 59,94 Hz es `59_940`.
    pub refresh_mhz: u32,
}

impl DisplayMode {
    pub fn validate(&self) -> Result<(), ProtocolError> {
        let dimensions = 1..=MAX_DIMENSION;
        if !dimensions.contains(&self.width) || !dimensions.contains(&self.height) {
            return Err(ProtocolError::InvalidField("resolución"));
        }
        if !(MIN_REFRESH_MHZ..=MAX_REFRESH_MHZ).contains(&self.refresh_mhz) {
            return Err(ProtocolError::InvalidField("frecuencia"));
        }
        Ok(())
    }
}

/// Formato del video que envía el host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    /// H.264 en formato Annex B.
    H264 = 1,
}

impl TryFrom<u8> for Codec {
    type Error = ProtocolError;

    fn try_from(value: u8) -> Result<Self, ProtocolError> {
        match value {
            1 => Ok(Self::H264),
            other => Err(ProtocolError::UnknownCodec(other)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub version: u16,
    pub min_version: u16,
    pub name: String,
    pub mode: DisplayMode,
    /// Funciones que admite el receptor. Puede haber algunas que no se conozcan.
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    pub version: u16,
    pub min_version: u16,
    pub codec: Codec,
    pub mode: DisplayMode,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub sequence: u64,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

/// El receptor ya terminó con todos los cuadros hasta `sequence`, incluidos los
/// que reemplazó por otros o no pudo usar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDone {
    pub sequence: u64,
    /// Si ese cuadro llegó a mostrarse. Solo entonces sirve para medir el retraso.
    pub shown: bool,
    /// Tiempo en el receptor, desde que llegó completo.
    pub receiver_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Hello(Hello),
    Welcome(Welcome),
    Reject {
        reason: String,
    },
    VideoFrame(VideoFrame),
    RequestKeyframe,
    Ping {
        timestamp_us: u64,
    },
    Pong {
        timestamp_us: u64,
    },
    Bye {
        reason: String,
    },
    FrameDone(FrameDone),
    /// Mensaje del PAKE. Los tres `Pair` solo se usan al emparejar.
    PairKey(Vec<u8>),
    PairConfirm([u8; 32]),
    PairName(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageKind {
    Hello = 1,
    Welcome = 2,
    Reject = 3,
    VideoFrame = 4,
    RequestKeyframe = 5,
    Ping = 6,
    Pong = 7,
    Bye = 8,
    FrameDone = 9,
    PairKey = 10,
    PairConfirm = 11,
    PairName = 12,
}

impl TryFrom<u8> for MessageKind {
    type Error = ProtocolError;

    fn try_from(value: u8) -> Result<Self, ProtocolError> {
        Ok(match value {
            1 => Self::Hello,
            2 => Self::Welcome,
            3 => Self::Reject,
            4 => Self::VideoFrame,
            5 => Self::RequestKeyframe,
            6 => Self::Ping,
            7 => Self::Pong,
            8 => Self::Bye,
            9 => Self::FrameDone,
            10 => Self::PairKey,
            11 => Self::PairConfirm,
            12 => Self::PairName,
            other => return Err(ProtocolError::UnknownKind(other)),
        })
    }
}

impl Message {
    pub fn kind(&self) -> MessageKind {
        match self {
            Self::Hello(_) => MessageKind::Hello,
            Self::Welcome(_) => MessageKind::Welcome,
            Self::Reject { .. } => MessageKind::Reject,
            Self::VideoFrame(_) => MessageKind::VideoFrame,
            Self::RequestKeyframe => MessageKind::RequestKeyframe,
            Self::Ping { .. } => MessageKind::Ping,
            Self::Pong { .. } => MessageKind::Pong,
            Self::Bye { .. } => MessageKind::Bye,
            Self::FrameDone(_) => MessageKind::FrameDone,
            Self::PairKey(_) => MessageKind::PairKey,
            Self::PairConfirm(_) => MessageKind::PairConfirm,
            Self::PairName(_) => MessageKind::PairName,
        }
    }
}
