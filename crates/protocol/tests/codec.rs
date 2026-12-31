// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use sharedesktop_protocol::{
    Codec, DisplayMode, FrameDone, HEADER_LEN, Header, Hello, MAX_CAPABILITIES, MAX_CAPABILITY_LEN,
    MAX_VIDEO_LEN, MIN_PROTOCOL_VERSION, Message, MessageKind, PROTOCOL_VERSION, ProtocolError,
    Role, VideoFrame, Welcome, decode, encode, shared_capabilities,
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
            min_version: MIN_PROTOCOL_VERSION,
            name: "Portátil de prueba".into(),
            mode: MODE,
            capabilities: vec!["audio".into(), "portapapeles".into()],
        }),
        Message::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            min_version: MIN_PROTOCOL_VERSION,
            codec: Codec::H264,
            mode: MODE,
            capabilities: Vec::new(),
        }),
        Message::Reject {
            reason: "ocupado".into(),
        },
        Message::VideoFrame(VideoFrame {
            sequence: u64::MAX,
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
        Message::FrameDone(FrameDone {
            sequence: u64::MAX,
            shown: true,
            receiver_us: 4_321,
        }),
        Message::PairKey(vec![9; 33]),
        Message::PairConfirm([3; 32]),
        Message::PairName("Otro portátil".into()),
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
    let header = [Role::Host, Role::Receiver, Role::Pairing]
        .into_iter()
        .find_map(|role| match Header::parse(*header, role) {
            Err(ProtocolError::NotAllowed(_)) => None,
            result => Some(result),
        })
        .unwrap()?;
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
        version: 3,
        min_version: 3,
        name: "PC".into(),
        mode: DisplayMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
        },
        capabilities: vec!["x".into()],
    });
    assert_eq!(
        encoded(&hello),
        [
            1, 0, 0, 0, 17, // cabecera
            0, 3, 0, 3, // versión y versión mínima
            2, b'P', b'C', // nombre
            0x80, 0x0f, // 1920
            0xb8, 0x08, // 1080
            0xe0, 0xd4, 0x03, // 60 000 mHz
            1, 1, b'x', // capacidades
        ]
    );
    let welcome = Message::Welcome(Welcome {
        version: 3,
        min_version: 3,
        codec: Codec::H264,
        mode: DisplayMode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
        },
        capabilities: Vec::new(),
    });
    assert_eq!(
        encoded(&welcome),
        [
            2, 0, 0, 0, 13, 0, 3, 0, 3, 1, 0x80, 0x0f, 0xb8, 0x08, 0xe0, 0xd4, 0x03, 0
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
            Message::VideoFrame(_) => 9,
            // Cualquier longitud hasta el máximo tiene un formato correcto.
            Message::PairKey(_) => 1,
            _ => payload.len(),
        };
        for end in 0..required {
            assert!(decode(message.kind(), &payload[..end]).is_err());
        }
    }
}

#[test]
fn cada_lado_acepta_solo_lo_suyo() {
    let limits = |kind: MessageKind| {
        [Role::Host, Role::Receiver, Role::Pairing].map(|role| {
            (0..=MAX_VIDEO_LEN.ilog2())
                .rev()
                .map(|power| 1_usize << power)
                .find(|&len| Header::parse(header(kind as u8, len), role).is_ok())
        })
    };
    const K: usize = 1024;
    for (kind, expected) in [
        (MessageKind::Hello, [Some(4 * K), None, None]),
        (MessageKind::Welcome, [None, Some(64 * K), None]),
        (MessageKind::Reject, [None, Some(64 * K), Some(K)]),
        (MessageKind::VideoFrame, [None, Some(MAX_VIDEO_LEN), None]),
        (MessageKind::RequestKeyframe, [Some(4 * K), None, None]),
        (MessageKind::Ping, [Some(4 * K), Some(64 * K), None]),
        (MessageKind::Pong, [Some(4 * K), Some(64 * K), None]),
        (MessageKind::Bye, [Some(4 * K), Some(64 * K), None]),
        (MessageKind::FrameDone, [Some(4 * K), None, None]),
        (MessageKind::PairKey, [None, None, Some(K)]),
        (MessageKind::PairConfirm, [None, None, Some(K)]),
        (MessageKind::PairName, [None, None, Some(K)]),
    ] {
        assert_eq!(limits(kind), expected, "{kind:?}");
    }
    let hello = MessageKind::Hello;
    assert_eq!(
        Header::parse(header(hello as u8, 4 * K + 1), Role::Host),
        Err(ProtocolError::TooLong {
            len: 4 * K + 1,
            max: 4 * K
        })
    );
    assert_eq!(
        Header::parse(header(MessageKind::VideoFrame as u8, 10), Role::Host),
        Err(ProtocolError::NotAllowed(MessageKind::VideoFrame))
    );
}

#[test]
fn el_saludo_mas_grande_cabe_en_el_limite_del_host() {
    let hello = Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        min_version: MIN_PROTOCOL_VERSION,
        name: "n".repeat(256),
        mode: MODE,
        capabilities: vec!["c".repeat(MAX_CAPABILITY_LEN); MAX_CAPABILITIES],
    });
    let bytes = encoded(&hello);
    assert!(Header::parse(*bytes.first_chunk().unwrap(), Role::Host).is_ok());
}

#[test]
fn capacidades_desconocidas_se_ignoran() {
    let theirs = ["holograma", "audio", "teletransporte"].map(String::from);
    assert_eq!(
        shared_capabilities(&["audio", "portapapeles"], &theirs),
        ["audio"]
    );
    assert!(shared_capabilities(&[], &theirs).is_empty());

    let many = |count, len| {
        encode(
            &Message::Welcome(Welcome {
                version: PROTOCOL_VERSION,
                min_version: MIN_PROTOCOL_VERSION,
                codec: Codec::H264,
                mode: MODE,
                capabilities: vec!["c".repeat(len); count],
            }),
            &mut Vec::new(),
        )
    };
    assert!(many(MAX_CAPABILITIES, MAX_CAPABILITY_LEN).is_ok());
    for (count, len) in [
        (MAX_CAPABILITIES + 1, 1),
        (1, MAX_CAPABILITY_LEN + 1),
        (1, 0),
    ] {
        assert_eq!(
            many(count, len),
            Err(ProtocolError::InvalidField("capacidades"))
        );
    }
}

/// Una versión posterior puede añadir campos al final del saludo.
#[test]
fn campos_nuevos_en_el_saludo_se_ignoran() {
    for message in all_messages() {
        let mut payload = encoded(&message)[HEADER_LEN..].to_vec();
        payload.extend([1, 2, 3]);
        let result = decode(message.kind(), &payload);
        match message {
            Message::Hello(_) | Message::Welcome(_) => assert_eq!(result, Ok(message)),
            Message::VideoFrame(_) | Message::PairKey(_) => {}
            _ => assert!(result.is_err(), "{message:?}"),
        }
    }
}

#[test]
fn video_demasiado_grande() {
    let frame = Message::VideoFrame(VideoFrame {
        sequence: 0,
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
    for kind in [0, 13, 255] {
        assert_eq!(
            Header::parse(header(kind, 0), Role::Host),
            Err(ProtocolError::UnknownKind(kind))
        );
    }
}

#[test]
fn version_distinta_se_detecta_aunque_cambie_el_resto() {
    // Una versión anterior, y una posterior que ya no admite la nuestra.
    for (payload, version) in [([0, 2, 1, b'a', 5], 2), ([0, 9, 0, 9, 255], 9)] {
        assert_eq!(
            decode(MessageKind::Hello, &payload),
            Err(ProtocolError::UnsupportedVersion(version))
        );
    }
    // Una posterior que sí la admite.
    let hello = &encoded(&all_messages()[0])[HEADER_LEN..];
    let mut newer = hello.to_vec();
    newer[1] = 9;
    assert!(matches!(
        decode(MessageKind::Hello, &newer),
        Ok(Message::Hello(Hello { version: 9, .. }))
    ));
}

#[test]
fn codec_desconocido() {
    for codec in [0, 2, 255] {
        assert_eq!(
            decode(
                MessageKind::Welcome,
                &[0, 3, 0, 3, codec, 1, 1, 0xe0, 0xd4, 0x03, 0]
            ),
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
            min_version: MIN_PROTOCOL_VERSION,
            codec: Codec::H264,
            mode,
            capabilities: Vec::new(),
        });
        assert!(matches!(
            encode(&welcome, &mut Vec::new()),
            Err(ProtocolError::InvalidField(_))
        ));
    }

    // Al recibir: ancho 0, motivo de 257 bytes, bytes sobrantes e indicador desconocido.
    assert_eq!(
        decode(
            MessageKind::Welcome,
            &[0, 3, 0, 3, 1, 0, 1, 0xe0, 0xd4, 0x03, 0]
        ),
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
    let mut frame = [0; 9];
    frame[8] = 2;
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
        kind in 1u8..=12,
        with_version in any::<bool>(),
        mut payload in proptest::collection::vec(any::<u8>(), 0..512),
    ) {
        for role in [Role::Host, Role::Receiver, Role::Pairing] {
            let _ = Header::parse(header, role);
        }
        // Con la versión correcta se llega también al resto de Hello y Welcome.
        if with_version && payload.len() >= 4 {
            payload[..2].copy_from_slice(&PROTOCOL_VERSION.to_be_bytes());
            payload[2..4].copy_from_slice(&MIN_PROTOCOL_VERSION.to_be_bytes());
        }
        let kind = MessageKind::try_from(kind).unwrap();
        if let Ok(message) = decode(kind, &payload) {
            // Todo lo que se acepta debe poder reenviarse igual.
            prop_assert_eq!(decode_whole(&encoded(&message)), Ok(message));
        }
    }
}
