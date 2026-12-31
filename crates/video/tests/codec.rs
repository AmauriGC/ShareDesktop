// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use sharedesktop_video::{
    Content, Decoder, Encoded, Encoder, I420Frame, OpenH264Decoder, OpenH264Encoder, VideoError,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 180;
const CONTENTS: [Content; 2] = [Content::Camera, Content::Screen];

/// Con 4 hilos aunque el equipo tenga menos núcleos: así cada cuadro lleva varias
/// porciones en todas las pruebas.
fn encoder(content: Content) -> OpenH264Encoder {
    OpenH264Encoder::with_threads(WIDTH, HEIGHT, 60.0, content, 4).unwrap()
}

fn decoder() -> OpenH264Decoder {
    OpenH264Decoder::new(WIDTH, HEIGHT).unwrap()
}

/// Degradado que se desplaza y cambia de brillo, distinto en cada cuadro.
fn image(index: usize) -> I420Frame {
    let mut frame = I420Frame::new(WIDTH, HEIGHT).unwrap();
    let planes = frame.planes_mut();
    for (position, value) in planes.y.iter_mut().enumerate() {
        let (x, y) = (position % WIDTH, position / WIDTH);
        *value = (40 + (x + y + index * 6) % 160) as u8;
    }
    for (position, value) in planes.u.iter_mut().enumerate() {
        *value = (90 + position % (WIDTH / 2) / 4) as u8;
    }
    planes.v.fill((100 + index % 40) as u8);
    frame
}

fn encode(encoder: &mut OpenH264Encoder, index: usize) -> (Vec<u8>, bool) {
    let mut data = Vec::new();
    match encoder.encode(&image(index), &mut data).unwrap() {
        Encoded::Frame { keyframe } => (data, keyframe),
        Encoded::Skipped => panic!("el codificador omitió el cuadro {index}"),
    }
}

/// Parecido entre dos imágenes, en decibelios. Más es mejor.
fn psnr(a: &I420Frame, b: &I420Frame) -> f64 {
    let (a, b) = (a.planes(), b.planes());
    let (mut error, mut count) = (0.0, 0.0);
    for (a, b) in [(a.y, b.y), (a.u, b.u), (a.v, b.v)] {
        assert_eq!(a.len(), b.len());
        for (&a, &b) in a.iter().zip(b) {
            error += (f64::from(a) - f64::from(b)).powi(2);
            count += 1.0;
        }
    }
    10.0 * (255.0 * 255.0 / (error / count).max(1e-9)).log10()
}

/// Cada llamada debe devolver la imagen que se acaba de codificar, no otra.
#[test]
fn cada_cuadro_sale_en_su_misma_llamada_y_se_parece() {
    for content in CONTENTS {
        let (mut encoder, mut decoder) = (encoder(content), decoder());
        let mut decoded = I420Frame::default();
        for index in 0..130 {
            let (data, keyframe) = encode(&mut encoder, index);
            assert_eq!(keyframe, index % 60 == 0, "cuadro {index}");
            assert_eq!(decoder.decode(&data, &mut decoded), Ok(true));
            assert_eq!((decoded.width(), decoded.height()), (WIDTH, HEIGHT));

            let same = psnr(&image(index), &decoded);
            assert!(same > 30.0, "cuadro {index}: {same:.1} dB");
            for other in [index.wrapping_sub(1), index + 1] {
                let other = psnr(&image(other % 1000), &decoded);
                assert!(same > other + 5.0, "cuadro {index}: {same:.1} y {other:.1}");
            }
        }
    }
}

/// Porciones de imagen que lleva un cuadro (unidades NAL de tipo 1 o 5).
fn slices(data: &[u8]) -> usize {
    data.windows(4)
        .filter(|bytes| bytes[..3] == [0, 0, 1] && matches!(bytes[3] & 0x1F, 1 | 5))
        .count()
}

#[test]
fn varios_hilos_parten_la_imagen() {
    for content in CONTENTS {
        let mut encoder = encoder(content);
        for index in 0..3 {
            assert!(
                slices(&encode(&mut encoder, index).0) >= 4,
                "cuadro {index}"
            );
        }
        let mut single = OpenH264Encoder::with_threads(WIDTH, HEIGHT, 60.0, content, 1);
        assert_eq!(slices(&encode(single.as_mut().unwrap(), 0).0), 1);
    }
}

/// El ruido es lo que más ocupa. Ni así debe fallar por el número de porciones.
#[test]
fn ruido_a_los_tamanos_limite() {
    for content in CONTENTS {
        for (width, height) in [(64, 64), (64, 2160), (3840, 64), (1920, 1200), (3840, 2160)] {
            let mut encoder =
                OpenH264Encoder::with_threads(width, height, 60.0, content, 4).unwrap();
            let mut decoder = OpenH264Decoder::new(width, height).unwrap();
            let (mut data, mut decoded) = (Vec::new(), I420Frame::default());
            let mut frame = I420Frame::new(width, height).unwrap();
            let mut state = 1_u32;
            for index in 0..4 {
                let planes = frame.planes_mut();
                for value in planes.y.iter_mut().chain(planes.u).chain(planes.v) {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *value = (state >> 24) as u8;
                }
                let encoded = encoder.encode(&frame, &mut data).unwrap();
                assert!(matches!(encoded, Encoded::Frame { .. }), "{width}x{height}");
                assert!(data.len() < 8 * 1024 * 1024, "{} bytes", data.len());
                assert_eq!(
                    decoder.decode(&data, &mut decoded),
                    Ok(true),
                    "{width}x{height}, cuadro {index}"
                );
            }
        }
    }
}

#[test]
fn cuadro_clave_a_peticion() {
    for content in CONTENTS {
        let mut encoder = encoder(content);
        encoder.request_keyframe();
        assert!(encode(&mut encoder, 0).1);
        assert!(!encode(&mut encoder, 1).1);
        encoder.request_keyframe();
        assert!(encode(&mut encoder, 2).1);
        assert!(!encode(&mut encoder, 3).1);
    }
}

#[test]
fn se_recupera_con_el_cuadro_clave_tras_una_perdida() {
    for content in CONTENTS {
        let (mut encoder, mut decoder) = (encoder(content), decoder());
        let mut decoded = I420Frame::default();
        for index in 0..5 {
            let (data, _) = encode(&mut encoder, index);
            decoder.decode(&data, &mut decoded).unwrap();
        }
        // Se pierde el 5. El 6 depende de él: puede fallar o salir mal.
        encode(&mut encoder, 5);
        let (data, _) = encode(&mut encoder, 6);
        let _ = decoder.decode(&data, &mut decoded);

        encoder.request_keyframe();
        for index in 7..12 {
            let (data, keyframe) = encode(&mut encoder, index);
            assert_eq!(keyframe, index == 7);
            assert_eq!(decoder.decode(&data, &mut decoded), Ok(true));
            assert!(psnr(&image(index), &decoded) > 30.0, "cuadro {index}");
        }
    }
}

#[test]
fn datos_danados_sin_panic_y_con_recuperacion() {
    for content in CONTENTS {
        let mut encoder = encoder(content);
        let (keyframe, _) = encode(&mut encoder, 0);
        let (delta, _) = encode(&mut encoder, 1);
        let mut decoded = I420Frame::default();
        // Generador fijo, para que un fallo se pueda repetir.
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        for round in 0..300 {
            let mut data = if round % 2 == 0 { &keyframe } else { &delta }.clone();
            match round % 3 {
                0 => data.truncate(random() as usize % data.len()),
                1 => {
                    for _ in 0..8 {
                        let position = random() as usize % data.len();
                        data[position] = random() as u8;
                    }
                }
                _ => data.iter_mut().for_each(|byte| *byte = random() as u8),
            }
            let mut decoder = decoder();
            decoder.decode(&keyframe, &mut decoded).unwrap();
            let _ = decoder.decode(&data, &mut decoded);

            // Igual que el receptor: decodificador nuevo y cuadro clave.
            if round % 30 == 0 {
                let mut decoder = self::decoder();
                assert_eq!(decoder.decode(&keyframe, &mut decoded), Ok(true));
                assert!(psnr(&image(0), &decoded) > 30.0);
            }
        }
    }
}

#[test]
fn tamanos_que_no_coinciden() {
    let mut encoder = encoder(Content::Screen);
    let other = I420Frame::new(640, 360).unwrap();
    assert!(matches!(
        encoder.encode(&other, &mut Vec::new()),
        Err(VideoError::WrongSize { .. })
    ));
    let (data, _) = encode(&mut encoder, 0);
    let mut decoder = OpenH264Decoder::new(640, 360).unwrap();
    assert!(matches!(
        decoder.decode(&data, &mut I420Frame::default()),
        Err(VideoError::WrongSize { .. })
    ));
    assert!(OpenH264Encoder::new(321, 180, 60.0, Content::Camera).is_err());
    assert!(OpenH264Decoder::new(8000, 4000).is_err());
}

#[test]
fn los_mbps_pedidos_cambian_el_peso() {
    // Ruido suave y distinto en cada cuadro: gasta todo lo que se le permita. Con uno
    // fuerte se pasa del límite pida lo que se pida.
    let mut seed = 1_u32;
    let mut noise = I420Frame::new(WIDTH, HEIGHT).unwrap();
    for content in CONTENTS {
        let mut bytes = |mbps: u32| -> usize {
            let mut encoder = encoder(content).with_bitrate(mbps * 1_000_000).unwrap();
            let mut data = Vec::new();
            let mut total = 0;
            for _ in 0..60 {
                for value in noise.planes_mut().y {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    *value = 16 + (seed >> 28) as u8;
                }
                encoder.encode(&noise, &mut data).unwrap();
                total += data.len();
            }
            total
        };
        let (low, high) = (bytes(1), bytes(8));
        assert!(low * 3 < high * 2, "{content:?}: {low} y {high}");
    }
}
