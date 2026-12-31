// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use sharedesktop_protocol::{
    Codec, DisplayMode, HEADER_LEN, Header, Hello, MAX_CONTROL_LEN, MAX_VIDEO_LEN, Message,
    MessageKind, PROTOCOL_VERSION, ProtocolError, VideoFrame, Welcome, decode, encode,
};

const MODE: DisplayMode = DisplayMode {
    width: 1920,
    height: 1080,
    refresh_mhz: 59_940,
};

fn all_messages() -> Vec<Message> {
    vec![
        Message::Hello(Hello {
            version: PROTOCOL_VERSION,
            name: "Portátil de prueba".into(),
            mode: MODE,
        }),
        Message::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            codec: Codec::H264,
            mode: MODE,
        }),
        Message::Reject {
            reason: "ocupado".into(),
        },
        Message::VideoFrame(VideoFrame {
            sequence: u64::MAX,
            timestamp_us: 1_234_567,
            sent_us: 1_234_999,
            keyframe: true,
            data: vec![7; 1000],
        }),
        Message::RequestKeyframe,
        Message::Ping {
            timestamp_us: u64::MAX,
        },
        Message::Pong { timestamp_us: 0 },
        Message::Bye {
            reason: "fin".into(),
        },
    ]
}

fn encoded(message: &Message) -> Vec<u8> {
    let mut buf = Vec::new();
    encode(message, &mut buf).unwrap();
    buf
}

fn decode_whole(bytes: &[u8]) -> Result<Message, ProtocolError> {
    let (header, payload) = bytes
        .split_first_chunk::<HEADER_LEN>()
        .ok_or(ProtocolError::Truncated)?;
    let header = Header::parse(*header)?;
    let payload = payload.get(..header.len).ok_or(ProtocolError::Truncated)?;
    decode(header.kind, payload)
}

fn header(kind: u8, len: usize) -> [u8; HEADER_LEN] {
    let len = u32::try_from(len).unwrap().to_be_bytes();
    [kind, len[0], len[1], len[2], len[3]]
}

#[test]
fn ida_y_vuelta_de_todos_los_mensajes() {
    // El mismo búfer para todos: no deben quedar restos del anterior.
    let mut buf = Vec::new();
    for message in all_messages() {
        encode(&message, &mut buf).unwrap();
        assert_eq!(decode_whole(&buf), Ok(message));
    }
}

#[test]
fn bytes_exactos_del_saludo() {
    let hello = Message::Hello(Hello {
        version: 2,
        name: "PC".into(),
        mode: DisplayMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
        },
    });
    assert_eq!(
        encoded(&hello),
        [
            1, 0, 0, 0, 12, // cabecera
            0, 2, // versión
            2, b'P', b'C', // nombre
            0x80, 0x0f, // 1920
            0xb8, 0x08, // 1080
            0xe0, 0xd4, 0x03, // 60 000 mHz
        ]
    );
    let welcome = Message::Welcome(Welcome {
        version: 2,
        codec: Codec::H264,
        mode: DisplayMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
        },
    });
    assert_eq!(
        encoded(&welcome),
        [
            2, 0, 0, 0, 10, 0, 2, 1, 0x80, 0x0f, 0xb8, 0x08, 0xe0, 0xd4, 0x03
        ]
    );
    let reject = Message::Reject {
        reason: "no".into(),
    };
    assert_eq!(encoded(&reject), [3, 0, 0, 0, 3, 2, b'n', b'o']);
}

#[test]
fn mensaje_truncado_en_cada_posicion() {
    for message in all_messages() {
        let bytes = encoded(&message);
        for end in 0..bytes.len() {
            assert_eq!(
                decode_whole(&bytes[..end]),
                Err(ProtocolError::Truncated),
                "{message:?} cortado en {end}"
            );
        }
        // Contenido corto con una cabecera coherente. Un video sin datos es válido.
        let payload = &bytes[HEADER_LEN..];
        let required = match message {
            Message::VideoFrame(_) => 25,
            _ => payload.len(),
        };
        for end in 0..required {
            assert!(decode(message.kind(), &payload[..end]).is_err());
        }
    }
}

#[test]
fn longitud_excesiva() {
    let control = MessageKind::Hello as u8;
    let video = MessageKind::VideoFrame as u8;
    assert!(Header::parse(header(control, MAX_CONTROL_LEN)).is_ok());
    assert!(Header::parse(header(video, MAX_VIDEO_LEN)).is_ok());
    for (kind, max) in [(control, MAX_CONTROL_LEN), (video, MAX_VIDEO_LEN)] {
        assert_eq!(
            Header::parse(header(kind, max + 1)),
            Err(ProtocolError::TooLong { len: max + 1, max })
        );
    }
    let frame = Message::VideoFrame(VideoFrame {
        sequence: 0,
        timestamp_us: 0,
        sent_us: 0,
        keyframe: false,
        data: vec![0; MAX_VIDEO_LEN],
    });
    assert!(matches!(
        encode(&frame, &mut Vec::new()),
        Err(ProtocolError::TooLong { .. })
    ));
}

#[test]
fn tipo_desconocido() {
    for kind in [0, 9, 255] {
        assert_eq!(
            Header::parse(header(kind, 0)),
            Err(ProtocolError::UnknownKind(kind))
        );
    }
}

#[test]
fn version_distinta_se_detecta_aunque_cambie_el_resto() {
    assert_eq!(
        decode(MessageKind::Hello, &[0, 3, 255, 255, 255]),
        Err(ProtocolError::UnsupportedVersion(3))
    );
}

#[test]
fn codec_desconocido() {
    for codec in [0, 2, 255] {
        assert_eq!(
            decode(MessageKind::Welcome, &[0, 2, codec, 1, 1, 0xe0, 0xd4, 0x03]),
            Err(ProtocolError::UnknownCodec(codec))
        );
    }
}

#[test]
fn valores_fuera_de_rango() {
    let bad_modes = [
        DisplayMode { width: 0, ..MODE },
        DisplayMode {
            height: 16_385,
            ..MODE
        },
        DisplayMode {
            refresh_mhz: 999,
            ..MODE
        },
        DisplayMode {
            refresh_mhz: 1_000_001,
            ..MODE
        },
    ];
    for mode in bad_modes {
        let welcome = Message::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            codec: Codec::H264,
            mode,
        });
        assert!(matches!(
            encode(&welcome, &mut Vec::new()),
            Err(ProtocolError::InvalidField(_))
        ));
    }

    // Al recibir: ancho 0, motivo de 257 bytes, bytes sobrantes e indicador desconocido.
    assert_eq!(
        decode(MessageKind::Welcome, &[0, 2, 1, 0, 1, 0xe0, 0xd4, 0x03]),
        Err(ProtocolError::InvalidField("resolución"))
    );
    let mut long_reason = vec![0x81, 0x02];
    long_reason.extend([b'a'; 257]);
    assert_eq!(
        decode(MessageKind::Bye, &long_reason),
        Err(ProtocolError::InvalidField("motivo"))
    );
    assert_eq!(
        decode(MessageKind::Ping, &[1, 0]),
        Err(ProtocolError::TrailingBytes(1))
    );
    assert_eq!(
        decode(MessageKind::RequestKeyframe, &[0]),
        Err(ProtocolError::TrailingBytes(1))
    );
    let mut frame = [0; 25];
    frame[24] = 2;
    assert!(matches!(
        decode(MessageKind::VideoFrame, &frame),
        Err(ProtocolError::InvalidField(_))
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn bytes_aleatorios_sin_panic(
        header in any::<[u8; HEADER_LEN]>(),
        kind in 1u8..=8,
        with_version in any::<bool>(),
        mut payload in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        let _ = Header::parse(header);
        // Con la versión correcta se llega también al resto de Hello y Welcome.
        if with_version && payload.len() >= 2 {
            payload[..2].copy_from_slice(&PROTOCOL_VERSION.to_be_bytes());
        }
        let kind = MessageKind::try_from(kind).unwrap();
        if let Ok(message) = decode(kind, &payload) {
            // Todo lo que se acepta debe poder reenviarse igual.
            prop_assert_eq!(decode_whole(&encoded(&message)), Ok(message));
        }
    }
}
