//! Codificador por GPU con OpenH264 como decodificador, que es lo que usa el receptor.
//! Se salta con un mensaje en los equipos sin GPU, como los del CI.
#![cfg(windows)]
// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use sharedesktop_platform_windows::HardwareEncoder;
use sharedesktop_video::{
    Decoder, Encoded, Encoder, EncoderSettings, I420Frame, KEYFRAME_INTERVAL, OpenH264Decoder,
    VideoError,
};

fn open(width: usize, height: usize) -> Option<HardwareEncoder> {
    let settings = EncoderSettings {
        width,
        height,
        frames_per_second: 60.0,
        bitrate: 10_000_000,
        keyframe_interval: KEYFRAME_INTERVAL,
    };
    HardwareEncoder::new(&settings)
        .map_err(|error| println!("Prueba saltada, sin GPU: {error}"))
        .ok()
}

/// Degradado que se desplaza, con una marca en cada esquina para ver el recorte.
fn image(width: usize, height: usize, index: usize) -> I420Frame {
    let mut frame = I420Frame::new(width, height).unwrap();
    let planes = frame.planes_mut();
    for (position, value) in planes.y.iter_mut().enumerate() {
        let (x, y) = (position % width, position / width);
        let corner = (x < 32 || x >= width - 32) && (y < 32 || y >= height - 32);
        *value = if corner {
            235
        } else {
            (40 + (x + y + index * 6) % 160) as u8
        };
    }
    planes.u.fill((90 + index % 30) as u8);
    planes.v.fill((150 - index % 30) as u8);
    frame
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let error: f64 = a
        .iter()
        .zip(b)
        .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
        .sum();
    10.0 * (255.0 * 255.0 / (error / a.len() as f64).max(1e-9)).log10()
}

#[test]
fn cada_cuadro_sale_en_su_misma_llamada() {
    // 1080 no es múltiplo de 16: comprueba el recorte.
    for (width, height, frames) in [(1920, 1080, 12), (1920, 1200, 6), (640, 360, 70)] {
        let Some(mut encoder) = open(width, height) else {
            return;
        };
        let mut decoder = OpenH264Decoder::new(width, height).unwrap();
        let (mut data, mut decoded) = (Vec::new(), I420Frame::default());
        for index in 0..frames {
            let original = image(width, height, index);
            let encoded = encoder.encode(&original, &mut data).unwrap();
            let keyframe = index == 0;
            assert_eq!(encoded, Encoded::Frame { keyframe }, "cuadro {index}");
            // Si hubiera cuadros B o recorte mal puesto, aquí se vería.
            assert_eq!(decoder.decode(&data, &mut decoded), Ok(true));
            let same = psnr(original.planes().y, decoded.planes().y);
            assert!(same > 30.0, "{width}x{height}, cuadro {index}: {same:.1}");
            let next = image(width, height, index + 1);
            let other = psnr(next.planes().y, decoded.planes().y);
            assert!(same > other + 5.0, "cuadro {index}: {same:.1} y {other:.1}");
            for (a, b) in [
                (original.planes().u, decoded.planes().u),
                (original.planes().v, decoded.planes().v),
            ] {
                assert!(psnr(a, b) > 35.0, "color del cuadro {index}");
            }
        }
    }
}

/// Lee un SPS de perfil Baseline bit a bit.
struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> u32 {
        (0..count).fold(0, |value, _| {
            let bit = self.data[self.position / 8] >> (7 - self.position % 8) & 1;
            self.position += 1;
            value << 1 | u32::from(bit)
        })
    }

    /// Número de longitud variable (Exp-Golomb).
    fn golomb(&mut self) -> u32 {
        let zeros = std::iter::from_fn(|| (self.take(1) == 0).then_some(())).count();
        (1 << zeros) - 1 + self.take(zeros)
    }
}

#[test]
fn el_video_declara_bt709_de_rango_limitado() {
    let Some(mut encoder) = open(1920, 1080) else {
        return;
    };
    let mut data = Vec::new();
    encoder.encode(&image(1920, 1080, 0), &mut data).unwrap();
    let start = data
        .windows(4)
        .position(|bytes| bytes == [0, 0, 1, 0x67] || bytes == [0, 0, 1, 0x27]);
    // Sin los bytes que evitan confundir los datos con el inicio de otra unidad.
    let mut sps: Vec<u8> = Vec::new();
    for &byte in data[start.unwrap() + 4..].iter().take(80) {
        if !(byte == 3 && sps.ends_with(&[0, 0])) {
            sps.push(byte);
        }
    }
    let mut bits = Bits {
        data: &sps,
        position: 0,
    };
    assert_eq!(bits.take(8), 66, "perfil Baseline");
    bits.take(16);
    bits.golomb();
    bits.golomb();
    let order = bits.golomb();
    assert_ne!(order, 1);
    if order == 0 {
        bits.golomb();
    }
    bits.golomb();
    bits.take(1);
    let (columns, rows) = (bits.golomb() + 1, bits.golomb() + 1);
    assert_eq!(bits.take(1), 1, "sin entrelazar");
    bits.take(1);
    assert_eq!(bits.take(1), 1, "hay recorte");
    let crop: Vec<_> = (0..4).map(|_| bits.golomb()).collect();
    assert_eq!(
        (columns * 16, rows * 16, crop),
        (1920, 1088, vec![0, 0, 0, 4])
    );
    assert_eq!(bits.take(1), 1, "hay información de color");
    if bits.take(1) == 1 && bits.take(8) == 255 {
        bits.take(32);
    }
    if bits.take(1) == 1 {
        bits.take(1);
    }
    assert_eq!(bits.take(1), 1, "hay tipo de señal");
    bits.take(3);
    assert_eq!(bits.take(1), 0, "rango limitado");
    assert_eq!(bits.take(1), 1, "hay descripción de color");
    assert_eq!([bits.take(8), bits.take(8), bits.take(8)], [1, 1, 1]);
}

#[test]
fn cuadro_clave_a_peticion_y_decodificable_solo() {
    let Some(mut encoder) = open(640, 360) else {
        return;
    };
    let mut data = Vec::new();
    for index in 0..12 {
        if index == 7 {
            encoder.request_keyframe();
        }
        let original = image(640, 360, index);
        let encoded = encoder.encode(&original, &mut data).unwrap();
        let keyframe = index == 0 || index == 7;
        assert_eq!(encoded, Encoded::Frame { keyframe }, "cuadro {index}");
        if keyframe {
            // Lleva SPS y PPS: un decodificador nuevo puede empezar aquí.
            let mut decoder = OpenH264Decoder::new(640, 360).unwrap();
            let mut decoded = I420Frame::default();
            assert_eq!(decoder.decode(&data, &mut decoded), Ok(true));
            assert!(psnr(original.planes().y, decoded.planes().y) > 30.0);
        }
    }
}

#[test]
fn pasar_a_negro_no_deja_ver_la_imagen_anterior() {
    let Some(mut encoder) = open(640, 360) else {
        return;
    };
    let mut decoder = OpenH264Decoder::new(640, 360).unwrap();
    let (mut data, mut decoded) = (Vec::new(), I420Frame::default());
    for index in 0..3 {
        encoder.encode(&image(640, 360, index), &mut data).unwrap();
        decoder.decode(&data, &mut decoded).unwrap();
    }
    let mut black = I420Frame::new(640, 360).unwrap();
    black.clear();
    encoder.request_keyframe();
    encoder.encode(&black, &mut data).unwrap();
    decoder.decode(&data, &mut decoded).unwrap();
    assert!(decoded.planes().y.iter().all(|&luma| luma <= 18));
}

#[test]
fn medidas_que_no_coinciden() {
    let Some(mut encoder) = open(640, 360) else {
        return;
    };
    let other = I420Frame::new(320, 180).unwrap();
    assert!(matches!(
        encoder.encode(&other, &mut Vec::new()),
        Err(VideoError::WrongSize { .. })
    ));
    // No es un fallo de la GPU: se puede seguir.
    let encoded = encoder.encode(&image(640, 360, 0), &mut Vec::new());
    assert_eq!(encoded, Ok(Encoded::Frame { keyframe: true }));
}
