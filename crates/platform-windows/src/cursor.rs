use sharedesktop_video::{Pointer, PointerPixel};
use windows::Win32::Graphics::Dxgi::{
    DXGI_OUTDUPL_POINTER_SHAPE_INFO, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR,
    DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR, DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME,
};

/// Convierte la forma que entrega Windows. `None` si las medidas no cuadran con
/// los datos o el tipo es desconocido.
pub fn pointer(info: &DXGI_OUTDUPL_POINTER_SHAPE_INFO, data: &[u8]) -> Option<Pointer> {
    let width = usize::try_from(info.Width).ok()?;
    let height = usize::try_from(info.Height).ok()?;
    let pitch = usize::try_from(info.Pitch).ok()?;
    if pitch == 0 || pitch.checked_mul(height)? > data.len() {
        return None;
    }
    let kind = i32::try_from(info.Type).ok()?;
    let rows = data.chunks_exact(pitch).take(height);
    let pixels = if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 {
        if width.div_ceil(8) > pitch {
            return None;
        }
        // La mitad superior es la máscara AND y la inferior, la XOR.
        let half = height / 2;
        let bit = |x: usize, y: usize| data[y * pitch + x / 8] & (0x80 >> (x % 8)) != 0;
        (0..half)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| match (bit(x, y), bit(x, y + half)) {
                (false, false) => PointerPixel::Blend([0; 3], 255),
                (false, true) => PointerPixel::Blend([255; 3], 255),
                (true, false) => PointerPixel::Blend([0; 3], 0),
                (true, true) => PointerPixel::Xor([255; 3]),
            })
            .collect()
    } else {
        if width.checked_mul(4)? > pitch {
            return None;
        }
        let convert: fn([u8; 4]) -> PointerPixel =
            if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 {
                |[b, g, r, alpha]| PointerPixel::Blend([b, g, r], alpha)
            } else if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 {
                |[b, g, r, mask]| match mask {
                    0 => PointerPixel::Blend([b, g, r], 255),
                    _ => PointerPixel::Xor([b, g, r]),
                }
            } else {
                return None;
            };
        rows.flat_map(|row| row[..width * 4].as_chunks::<4>().0)
            .map(|&pixel| convert(pixel))
            .collect()
    };
    Pointer::new(width, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(kind: i32, width: u32, height: u32, pitch: u32) -> DXGI_OUTDUPL_POINTER_SHAPE_INFO {
        DXGI_OUTDUPL_POINTER_SHAPE_INFO {
            Type: kind as u32,
            Width: width,
            Height: height,
            Pitch: pitch,
            ..Default::default()
        }
    }

    #[test]
    fn monocromo() {
        let info = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0, 4, 2, 2);
        // AND 0011 y XOR 0101: negro, blanco, transparente e invertido.
        let expected = vec![
            PointerPixel::Blend([0; 3], 255),
            PointerPixel::Blend([255; 3], 255),
            PointerPixel::Blend([0; 3], 0),
            PointerPixel::Xor([255; 3]),
        ];
        assert_eq!(
            pointer(&info, &[0b0011_0000, 0, 0b0101_0000, 0]),
            Pointer::new(4, expected)
        );
    }

    #[test]
    fn color_y_color_con_mascara() {
        // El relleno de cada fila (9) no se usa.
        let data = [1, 2, 3, 0, 4, 5, 6, 255, 9, 9, 9, 9];
        let color = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0, 2, 1, 12);
        let expected = vec![
            PointerPixel::Blend([1, 2, 3], 0),
            PointerPixel::Blend([4, 5, 6], 255),
        ];
        assert_eq!(pointer(&color, &data), Pointer::new(2, expected));

        let masked = info(DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0, 2, 1, 12);
        let expected = vec![
            PointerPixel::Blend([1, 2, 3], 255),
            PointerPixel::Xor([4, 5, 6]),
        ];
        assert_eq!(pointer(&masked, &data), Pointer::new(2, expected));
    }

    #[test]
    fn medidas_que_no_cuadran() {
        let data = [0; 64];
        for kind in [1, 2, 4] {
            for (width, height, pitch) in [
                (0, 0, 0),
                (0, 4, 16),
                (4, 0, 16),
                (4, 5, 16),
                (200, 4, 16),
                (u32::MAX, u32::MAX, u32::MAX),
            ] {
                assert!(pointer(&info(kind, width, height, pitch), &data).is_none());
            }
        }
        assert!(pointer(&info(3, 4, 4, 16), &data).is_none());
        // Con una sola fila monocroma falta la segunda máscara.
        assert!(pointer(&info(1, 4, 1, 16), &data).is_none());
    }
}
