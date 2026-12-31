use serde::{Serialize, de::DeserializeOwned};

use crate::{
    Codec, DisplayMode, Hello, Message, MessageKind, PROTOCOL_VERSION, ProtocolError, VideoFrame,
    Welcome,
};

pub const HEADER_LEN: usize = 5;
pub const MAX_CONTROL_LEN: usize = 64 * 1024;
pub const MAX_VIDEO_LEN: usize = 8 * 1024 * 1024;

const MAX_TEXT_LEN: usize = 256;
const FLAG_KEYFRAME: u8 = 1;

/// Cabecera ya validada: tipo conocido y longitud dentro del límite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kind: MessageKind,
    pub len: usize,
}

impl Header {
    /// Se llama antes de reservar memoria para el contenido.
    pub fn parse(bytes: [u8; HEADER_LEN]) -> Result<Self, ProtocolError> {
        let [kind, len @ ..] = bytes;
        let kind = MessageKind::try_from(kind)?;
        let len = usize::try_from(u32::from_be_bytes(len)).unwrap_or(usize::MAX);
        check_len(kind, len)?;
        Ok(Self { kind, len })
    }
}

/// Escribe cabecera y contenido en `buf`, que se vacía antes para reutilizarlo.
pub fn encode(message: &Message, buf: &mut Vec<u8>) -> Result<(), ProtocolError> {
    let kind = message.kind();
    buf.clear();
    buf.extend_from_slice(&[kind as u8, 0, 0, 0, 0]);
    match message {
        Message::Hello(hello) => {
            check_text(&hello.name, "nombre")?;
            hello.mode.validate()?;
            buf.extend_from_slice(&hello.version.to_be_bytes());
            write_postcard(&(&hello.name, hello.mode), buf)?;
        }
        Message::Welcome(welcome) => {
            welcome.mode.validate()?;
            buf.extend_from_slice(&welcome.version.to_be_bytes());
            buf.push(welcome.codec as u8);
            write_postcard(&welcome.mode, buf)?;
        }
        Message::Reject { reason } | Message::Bye { reason } => {
            check_text(reason, "motivo")?;
            write_postcard(reason, buf)?;
        }
        Message::VideoFrame(frame) => {
            buf.extend_from_slice(&frame.sequence.to_be_bytes());
            buf.extend_from_slice(&frame.timestamp_us.to_be_bytes());
            buf.extend_from_slice(&frame.sent_us.to_be_bytes());
            buf.push(if frame.keyframe { FLAG_KEYFRAME } else { 0 });
            buf.extend_from_slice(&frame.data);
        }
        Message::RequestKeyframe => {}
        Message::Ping { timestamp_us } | Message::Pong { timestamp_us } => {
            write_postcard(timestamp_us, buf)?;
        }
    }

    let len = buf.len() - HEADER_LEN;
    let max = check_len(kind, len)?;
    let len = u32::try_from(len).map_err(|_| ProtocolError::TooLong { len, max })?;
    buf[1..HEADER_LEN].copy_from_slice(&len.to_be_bytes());
    Ok(())
}

/// Interpreta el contenido de un mensaje, sin la cabecera.
pub fn decode(kind: MessageKind, payload: &[u8]) -> Result<Message, ProtocolError> {
    check_len(kind, payload.len())?;
    Ok(match kind {
        MessageKind::Hello => {
            let (version, rest) = split_version(payload)?;
            let (name, mode): (String, DisplayMode) = read_postcard(rest)?;
            check_text(&name, "nombre")?;
            mode.validate()?;
            Message::Hello(Hello {
                version,
                name,
                mode,
            })
        }
        MessageKind::Welcome => {
            let (version, rest) = split_version(payload)?;
            let (&codec, rest) = rest.split_first().ok_or(ProtocolError::Truncated)?;
            let codec = Codec::try_from(codec)?;
            let mode: DisplayMode = read_postcard(rest)?;
            mode.validate()?;
            Message::Welcome(Welcome {
                version,
                codec,
                mode,
            })
        }
        MessageKind::Reject => Message::Reject {
            reason: read_reason(payload)?,
        },
        MessageKind::Bye => Message::Bye {
            reason: read_reason(payload)?,
        },
        MessageKind::VideoFrame => Message::VideoFrame(read_video(payload)?),
        MessageKind::RequestKeyframe => {
            if !payload.is_empty() {
                return Err(ProtocolError::TrailingBytes(payload.len()));
            }
            Message::RequestKeyframe
        }
        MessageKind::Ping => Message::Ping {
            timestamp_us: read_postcard(payload)?,
        },
        MessageKind::Pong => Message::Pong {
            timestamp_us: read_postcard(payload)?,
        },
    })
}

fn check_len(kind: MessageKind, len: usize) -> Result<usize, ProtocolError> {
    let max = match kind {
        MessageKind::VideoFrame => MAX_VIDEO_LEN,
        _ => MAX_CONTROL_LEN,
    };
    if len > max {
        return Err(ProtocolError::TooLong { len, max });
    }
    Ok(max)
}

fn check_text(text: &str, field: &'static str) -> Result<(), ProtocolError> {
    if text.len() > MAX_TEXT_LEN {
        return Err(ProtocolError::InvalidField(field));
    }
    Ok(())
}

/// La versión va primero y en formato fijo: así se puede leer, y rechazar con
/// un motivo claro, aunque otra versión cambie el resto del mensaje.
fn split_version(payload: &[u8]) -> Result<(u16, &[u8]), ProtocolError> {
    let (version, rest) = payload
        .split_first_chunk::<2>()
        .ok_or(ProtocolError::Truncated)?;
    let version = u16::from_be_bytes(*version);
    if version != PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(version));
    }
    Ok((version, rest))
}

fn read_video(payload: &[u8]) -> Result<VideoFrame, ProtocolError> {
    let (sequence, rest) = payload
        .split_first_chunk::<8>()
        .ok_or(ProtocolError::Truncated)?;
    let (timestamp, rest) = rest
        .split_first_chunk::<8>()
        .ok_or(ProtocolError::Truncated)?;
    let (sent, rest) = rest
        .split_first_chunk::<8>()
        .ok_or(ProtocolError::Truncated)?;
    let (flags, data) = rest.split_first().ok_or(ProtocolError::Truncated)?;
    if flags & !FLAG_KEYFRAME != 0 {
        return Err(ProtocolError::InvalidField("indicadores de video"));
    }
    Ok(VideoFrame {
        sequence: u64::from_be_bytes(*sequence),
        timestamp_us: u64::from_be_bytes(*timestamp),
        sent_us: u64::from_be_bytes(*sent),
        keyframe: flags & FLAG_KEYFRAME != 0,
        data: data.to_vec(),
    })
}

fn read_reason(payload: &[u8]) -> Result<String, ProtocolError> {
    let reason: String = read_postcard(payload)?;
    check_text(&reason, "motivo")?;
    Ok(reason)
}

fn read_postcard<T: DeserializeOwned>(payload: &[u8]) -> Result<T, ProtocolError> {
    let (value, rest) = postcard::take_from_bytes(payload).map_err(|error| match error {
        postcard::Error::DeserializeUnexpectedEnd => ProtocolError::Truncated,
        _ => ProtocolError::Malformed,
    })?;
    if !rest.is_empty() {
        return Err(ProtocolError::TrailingBytes(rest.len()));
    }
    Ok(value)
}

fn write_postcard<T: Serialize>(value: &T, buf: &mut Vec<u8>) -> Result<(), ProtocolError> {
    postcard::to_io(value, buf)
        .map(|_| ())
        .map_err(|_| ProtocolError::Malformed)
}
