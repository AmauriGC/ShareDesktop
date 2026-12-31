//! Imagen de fondo elegida por el usuario. La página la reduce y la vuelve a guardar
//! como JPEG, así que aquí solo se acepta eso, y se comprueba.

use base64::{Engine, engine::general_purpose::STANDARD};

const PREFIX: &str = "data:image/jpeg;base64,";
const MAX_BYTES: usize = 6 * 1024 * 1024;
const MAX_SIDE: u16 = 4096;

/// Bytes del JPEG que viene como `data:image/jpeg;base64,…`.
pub fn decode(data: &str) -> Result<Vec<u8>, String> {
    let text = data
        .strip_prefix(PREFIX)
        .ok_or("esa imagen no se puede usar")?;
    if text.len() > MAX_BYTES / 3 * 4 {
        return Err("la imagen es demasiado grande".into());
    }
    let bytes = STANDARD
        .decode(text)
        .map_err(|_| "la imagen está dañada".to_string())?;
    check(&bytes)?;
    Ok(bytes)
}

pub fn encode(bytes: &[u8]) -> Result<String, String> {
    check(bytes)?;
    Ok(format!("{PREFIX}{}", STANDARD.encode(bytes)))
}

fn check(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_BYTES {
        return Err("la imagen es demasiado grande".into());
    }
    match size(bytes) {
        Some((1..=MAX_SIDE, 1..=MAX_SIDE)) => Ok(()),
        Some(_) => Err("la imagen es demasiado grande".into()),
        None => Err("la imagen está dañada".into()),
    }
}

/// Ancho y alto declarados en un JPEG.
fn size(bytes: &[u8]) -> Option<(u16, u16)> {
    let mut rest = bytes.strip_prefix(&[0xFF, 0xD8])?;
    loop {
        let [0xFF, marker, high, low, ..] = *rest else {
            return None;
        };
        let length = usize::from(u16::from_be_bytes([high, low]));
        // C4, C8 y CC comparten rango, pero no describen la imagen.
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let height = u16::from_be_bytes([*rest.get(5)?, *rest.get(6)?]);
            let width = u16::from_be_bytes([*rest.get(7)?, *rest.get(8)?]);
            return Some((width, height));
        }
        // Con DA empiezan los datos: ya no puede aparecer.
        if marker == 0xDA || length < 2 {
            return None;
        }
        rest = rest.get(2 + length..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC0, 0, 11, 8];
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend([1, 1, 0x11, 0]);
        bytes
    }

    #[test]
    fn solo_acepta_jpeg_de_tamano_razonable() {
        let good = jpeg(1920, 1080);
        assert_eq!(size(&good), Some((1920, 1080)));
        assert_eq!(decode(&encode(&good).unwrap()).unwrap(), good);
        assert!(encode(&jpeg(5000, 100)).is_err());
        assert!(encode(&jpeg(0, 100)).is_err());
        let huge = format!("{PREFIX}{}", "A".repeat(MAX_BYTES * 2));
        for bad in [
            "",
            "https://ejemplo.invalid/foto.jpg",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "data:image/jpeg;base64,PHN2Zz4=",
            "data:image/jpeg;base64,no es base64",
            &huge,
        ] {
            assert!(decode(bad).is_err(), "{bad:.40}");
        }
    }

    #[test]
    fn un_jpeg_cortado_no_hace_fallar() {
        let good = jpeg(100, 100);
        for length in 0..good.len() {
            let _ = size(&good[..length]);
        }
        assert_eq!(size(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0]), None);
    }
}
