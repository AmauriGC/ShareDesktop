// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use sharedesktop_video::{
    Decoder, Encoded, Encoder, I420Frame, OpenH264Decoder, OpenH264Encoder, VideoError,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 180;

fn encoder() -> OpenH264Encoder {
    OpenH264Encoder::new(WIDTH, HEIGHT, 60.0).unwrap()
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
    let (mut encoder, mut decoder) = (encoder(), decoder());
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

#[test]
fn cuadro_clave_a_peticion() {
    let mut encoder = encoder();
    encoder.request_keyframe();
    assert!(encode(&mut encoder, 0).1);
    assert!(!encode(&mut encoder, 1).1);
    encoder.request_keyframe();
    assert!(encode(&mut encoder, 2).1);
    assert!(!encode(&mut encoder, 3).1);
}

#[test]
fn se_recupera_con_el_cuadro_clave_tras_una_perdida() {
    let (mut encoder, mut decoder) = (encoder(), decoder());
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

#[test]
fn datos_danados_sin_panic_y_con_recuperacion() {
    let mut encoder = encoder();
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

#[test]
fn tamanos_que_no_coinciden() {
    let mut encoder = encoder();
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
    assert!(OpenH264Encoder::new(321, 180, 60.0).is_err());
    assert!(OpenH264Decoder::new(8000, 4000).is_err());
}
