use serde::{Serialize, de::DeserializeOwned};

use crate::{
    Codec, DisplayMode, FrameDone, Hello, MIN_PROTOCOL_VERSION, Message, MessageKind,
    PROTOCOL_VERSION, ProtocolError, VideoFrame, Welcome, capabilities,
};

pub const HEADER_LEN: usize = 5;
pub const MAX_VIDEO_LEN: usize = 8 * 1024 * 1024;

const MAX_TEXT_LEN: usize = 256;
const MAX_PAIR_KEY_LEN: usize = 64;
const FLAG_KEYFRAME: u8 = 1;

/// Quién recibe. Decide qué mensajes acepta y de qué tamaño, para no reservar
/// memoria por algo que ese lado nunca espera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host,
    Receiver,
    /// Cualquiera de los dos al emparejar, cuando todavía no hay confianza.
    Pairing,
}

impl Role {
    /// Tamaño máximo, o `None` si no acepta ese mensaje.
    fn max_len(self, kind: MessageKind) -> Option<usize> {
        use MessageKind::{
            Bye, FrameDone, Hello, PairConfirm, PairKey, PairName, Ping, Pong, Reject,
            RequestKeyframe, VideoFrame, Welcome,
        };
        match (self, kind) {
            (Self::Host, Hello | RequestKeyframe | FrameDone | Ping | Pong | Bye) => Some(4 * 1024),
            (Self::Receiver, Welcome | Reject | Ping | Pong | Bye) => Some(64 * 1024),
            (Self::Receiver, VideoFrame) => Some(MAX_VIDEO_LEN),
            (Self::Pairing, PairKey | PairConfirm | PairName | Reject) => Some(1024),
            _ => None,
        }
    }
}

/// Cabecera ya validada: tipo conocido y longitud dentro del límite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kind: MessageKind,
    pub len: usize,
}

impl Header {
    /// Se llama antes de reservar memoria para el contenido.
    pub fn parse(bytes: [u8; HEADER_LEN], role: Role) -> Result<Self, ProtocolError> {
        let [kind, len @ ..] = bytes;
        let kind = MessageKind::try_from(kind)?;
        let len = usize::try_from(u32::from_be_bytes(len)).unwrap_or(usize::MAX);
        let max = role.max_len(kind).ok_or(ProtocolError::NotAllowed(kind))?;
        if len > max {
            return Err(ProtocolError::TooLong { len, max });
        }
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
            capabilities::check(&hello.capabilities)?;
            buf.extend_from_slice(&hello.version.to_be_bytes());
            buf.extend_from_slice(&hello.min_version.to_be_bytes());
            write_postcard(&(&hello.name, hello.mode, &hello.capabilities), buf)?;
        }
        Message::Welcome(welcome) => {
            welcome.mode.validate()?;
            capabilities::check(&welcome.capabilities)?;
            buf.extend_from_slice(&welcome.version.to_be_bytes());
            buf.extend_from_slice(&welcome.min_version.to_be_bytes());
            buf.push(welcome.codec as u8);
            write_postcard(&(welcome.mode, &welcome.capabilities), buf)?;
        }
        Message::Reject { reason } | Message::Bye { reason } => {
            check_text(reason, "motivo")?;
            write_postcard(reason, buf)?;
        }
        Message::VideoFrame(frame) => {
            buf.extend_from_slice(&frame.sequence.to_be_bytes());
            buf.push(if frame.keyframe { FLAG_KEYFRAME } else { 0 });
            buf.extend_from_slice(&frame.data);
        }
        Message::RequestKeyframe => {}
        Message::Ping { timestamp_us } | Message::Pong { timestamp_us } => {
            write_postcard(timestamp_us, buf)?;
        }
        Message::FrameDone(done) => {
            write_postcard(&(done.sequence, done.shown, done.receiver_us), buf)?;
        }
        Message::PairKey(key) => {
            check_pair_key(key)?;
            buf.extend_from_slice(key);
        }
        Message::PairConfirm(code) => buf.extend_from_slice(code),
        Message::PairName(name) => {
            check_text(name, "nombre")?;
            write_postcard(name, buf)?;
        }
    }

    // Lo demás ya tiene límites propios, mucho menores.
    let (len, max) = (buf.len() - HEADER_LEN, MAX_VIDEO_LEN);
    if len > max {
        return Err(ProtocolError::TooLong { len, max });
    }
    let len = u32::try_from(len).map_err(|_| ProtocolError::TooLong { len, max })?;
    buf[1..HEADER_LEN].copy_from_slice(&len.to_be_bytes());
    Ok(())
}

/// Interpreta el contenido de un mensaje, sin la cabecera.
pub fn decode(kind: MessageKind, payload: &[u8]) -> Result<Message, ProtocolError> {
    Ok(match kind {
        MessageKind::Hello => {
            let (version, min_version, rest) = split_versions(payload)?;
            // Lo que sobre son campos de una versión posterior.
            let ((name, mode, capabilities), _): ((String, DisplayMode, Vec<String>), _) =
                take_postcard(rest)?;
            check_text(&name, "nombre")?;
            mode.validate()?;
            capabilities::check(&capabilities)?;
            Message::Hello(Hello {
                version,
                min_version,
                name,
                mode,
                capabilities,
            })
        }
        MessageKind::Welcome => {
            let (version, min_version, rest) = split_versions(payload)?;
            let (&codec, rest) = rest.split_first().ok_or(ProtocolError::Truncated)?;
            let codec = Codec::try_from(codec)?;
            let ((mode, capabilities), _): ((DisplayMode, Vec<String>), _) = take_postcard(rest)?;
            mode.validate()?;
            capabilities::check(&capabilities)?;
            Message::Welcome(Welcome {
                version,
                min_version,
                codec,
                mode,
                capabilities,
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
        MessageKind::FrameDone => {
            let (sequence, shown, receiver_us) = read_postcard(payload)?;
            Message::FrameDone(FrameDone {
                sequence,
                shown,
                receiver_us,
            })
        }
        MessageKind::PairKey => {
            check_pair_key(payload)?;
            Message::PairKey(payload.to_vec())
        }
        MessageKind::PairConfirm => Message::PairConfirm(
            payload
                .try_into()
                .map_err(|_| ProtocolError::InvalidField("confirmación"))?,
        ),
        MessageKind::PairName => {
            let name: String = read_postcard(payload)?;
            check_text(&name, "nombre")?;
            Message::PairName(name)
        }
    })
}

fn check_pair_key(key: &[u8]) -> Result<(), ProtocolError> {
    if key.is_empty() || key.len() > MAX_PAIR_KEY_LEN {
        return Err(ProtocolError::InvalidField("clave de emparejamiento"));
    }
    Ok(())
}

fn check_text(text: &str, field: &'static str) -> Result<(), ProtocolError> {
    if text.len() > MAX_TEXT_LEN {
        return Err(ProtocolError::InvalidField(field));
    }
    Ok(())
}

/// Las versiones van primero y en formato fijo: así se pueden leer, y rechazar
/// con un motivo claro, aunque otra versión cambie el resto del mensaje.
fn split_versions(payload: &[u8]) -> Result<(u16, u16, &[u8]), ProtocolError> {
    let (version, rest) = payload
        .split_first_chunk::<2>()
        .ok_or(ProtocolError::Truncated)?;
    let version = u16::from_be_bytes(*version);
    // Antes de la 3 no se enviaba la versión mínima.
    if version < MIN_PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(version));
    }
    let (min_version, rest) = rest
        .split_first_chunk::<2>()
        .ok_or(ProtocolError::Truncated)?;
    let min_version = u16::from_be_bytes(*min_version);
    if min_version > PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(version));
    }
    Ok((version, min_version, rest))
}

fn read_video(payload: &[u8]) -> Result<VideoFrame, ProtocolError> {
    let (sequence, rest) = payload
        .split_first_chunk::<8>()
        .ok_or(ProtocolError::Truncated)?;
    let (flags, data) = rest.split_first().ok_or(ProtocolError::Truncated)?;
    if flags & !FLAG_KEYFRAME != 0 {
        return Err(ProtocolError::InvalidField("indicadores de video"));
    }
    Ok(VideoFrame {
        sequence: u64::from_be_bytes(*sequence),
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
    let (value, rest) = take_postcard(payload)?;
    if !rest.is_empty() {
        return Err(ProtocolError::TrailingBytes(rest.len()));
    }
    Ok(value)
}

fn take_postcard<T: DeserializeOwned>(payload: &[u8]) -> Result<(T, &[u8]), ProtocolError> {
    postcard::take_from_bytes(payload).map_err(|error| match error {
        postcard::Error::DeserializeUnexpectedEnd => ProtocolError::Truncated,
        _ => ProtocolError::Malformed,
    })
}

fn write_postcard<T: Serialize>(value: &T, buf: &mut Vec<u8>) -> Result<(), ProtocolError> {
    postcard::to_io(value, buf)
        .map(|_| ())
        .map_err(|_| ProtocolError::Malformed)
}
