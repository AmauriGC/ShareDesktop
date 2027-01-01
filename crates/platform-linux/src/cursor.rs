//! El cursor, que llega aparte de la imagen: posición siempre y dibujo solo si cambia.

use pipewire::spa::param::video::VideoFormat;
use sharedesktop_video::{Pointer, PointerPixel};

/// Lado máximo de un dibujo creíble.
pub const MAX_SIDE: usize = 1024;
/// Lo que ocupa `spa_meta_cursor`.
pub const CURSOR_BYTES: usize = 28;
/// Lo que ocupa `spa_meta_bitmap`.
pub const BITMAP_BYTES: usize = 20;

/// Lo último que se sabe del cursor.
///
/// Se conserva al reconectar: GNOME no repite el dibujo, solo manda el siguiente distinto.
#[derive(Debug, Default)]
pub struct Cursor {
    /// Punto de la pantalla que señala. `None` si no está en ella.
    target: Option<(i32, i32)>,
    /// Dónde señala dentro de su dibujo.
    hotspot: (i32, i32),
    /// Su último dibujo es vacío: el programa lo ocultó.
    hidden: bool,
}

impl Cursor {
    /// Lee los datos de un búfer. Devuelve el dibujo si trae uno nuevo.
    pub fn read(&mut self, meta: &[u8]) -> Option<Pointer> {
        let header = Fields(meta.get(..CURSOR_BYTES)?);
        // GNOME pone 0 cuando el cursor no está en esta pantalla.
        if header.unsigned(0)? == 0 {
            self.target = None;
            return None;
        }
        self.target = Some((header.signed(2)?, header.signed(3)?));
        let offset = usize::try_from(header.unsigned(6)?).ok()?;
        if offset < CURSOR_BYTES {
            return None;
        }
        let bitmap = meta.get(offset..)?;
        if is_empty(bitmap)? {
            self.hidden = true;
            return None;
        }
        // Uno que no se entiende deja el anterior.
        let pointer = draw(bitmap)?;
        self.hidden = false;
        self.hotspot = (header.signed(4)?, header.signed(5)?);
        Some(pointer)
    }

    /// Esquina superior izquierda del dibujo, o `None` si no se ve.
    pub fn corner(&self) -> Option<(i32, i32)> {
        let (x, y) = self.target.filter(|_| !self.hidden)?;
        Some((
            x.saturating_sub(self.hotspot.0),
            y.saturating_sub(self.hotspot.1),
        ))
    }
}

/// Campos de 32 bits seguidos.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn unsigned(&self, index: usize) -> Option<u32> {
        let bytes = self.0.get(index * 4..)?.first_chunk()?;
        Some(u32::from_ne_bytes(*bytes))
    }

    fn signed(&self, index: usize) -> Option<i32> {
        self.unsigned(index).map(u32::cast_signed)
    }
}

/// Sin formato, sin tamaño o sin píxeles significa que no se ve.
fn is_empty(bitmap: &[u8]) -> Option<bool> {
    let fields = Fields(bitmap.get(..BITMAP_BYTES)?);
    Some(
        [0, 1, 2, 4]
            .map(|index| fields.unsigned(index))
            .contains(&Some(0)),
    )
}

fn draw(bitmap: &[u8]) -> Option<Pointer> {
    let fields = Fields(bitmap.get(..BITMAP_BYTES)?);
    let side = |index| {
        let side = usize::try_from(fields.unsigned(index)?).ok()?;
        (1..=MAX_SIDE).contains(&side).then_some(side)
    };
    let (width, height) = (side(1)?, side(2)?);
    let stride = usize::try_from(fields.signed(3)?).ok()?;
    let pixels = bitmap.get(usize::try_from(fields.unsigned(4)?).ok()?..)?;
    let needed = stride.checked_mul(height - 1)?.checked_add(width * 4)?;
    if stride < width * 4 || pixels.len() < needed {
        return None;
    }
    let format = VideoFormat::from_raw(fields.unsigned(0)?);
    let to_bgr: fn([u8; 4]) -> [u8; 3] = if format == VideoFormat::RGBA {
        |[r, g, b, _]| [b, g, r]
    } else if format == VideoFormat::BGRA {
        |[b, g, r, _]| [b, g, r]
    } else {
        return None;
    };
    let pixels = pixels
        .chunks(stride)
        .take(height)
        .flat_map(|row| row[..width * 4].as_chunks::<4>().0)
        .map(|&pixel| {
            let alpha = pixel[3];
            PointerPixel::Blend(to_bgr(pixel).map(|color| straight(color, alpha)), alpha)
        })
        .collect();
    Pointer::new(width, pixels)
}

/// GNOME entrega cada color ya multiplicado por su opacidad; aquí se deshace.
fn straight(color: u8, alpha: u8) -> u8 {
    if alpha == 0 {
        return 0;
    }
    let (color, alpha) = (u32::from(color), u32::from(alpha));
    ((color * 255 + alpha / 2) / alpha).min(255) as u8
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn meta(fields: [i32; 7], bitmap: Option<([i32; 5], &[u8])>) -> Vec<u8> {
        let bytes = |fields: &[i32]| -> Vec<u8> {
            fields
                .iter()
                .flat_map(|field| field.to_ne_bytes())
                .collect()
        };
        let mut meta = bytes(&fields);
        if let Some((fields, pixels)) = bitmap {
            meta.extend(bytes(&fields));
            meta.extend(pixels);
        }
        meta
    }

    const RGBA: i32 = pipewire::spa::sys::SPA_VIDEO_FORMAT_RGBA.cast_signed();

    #[test]
    fn el_dibujo_y_su_punto_se_conservan_al_moverse() {
        let mut cursor = Cursor::default();
        // Un píxel rojo opaco y otro rojo a media opacidad, ya multiplicado.
        let pixels = [255, 0, 0, 255, 128, 0, 0, 128];
        let drawn = meta(
            [1, 0, 50, 40, 3, 2, 28],
            Some(([RGBA, 2, 1, 8, 20], &pixels)),
        );
        let red = [0, 0, 255];
        assert_eq!(
            cursor.read(&drawn),
            Pointer::new(
                2,
                vec![PointerPixel::Blend(red, 255), PointerPixel::Blend(red, 128)]
            )
        );
        assert_eq!(cursor.corner(), Some((47, 38)));
        // GNOME manda el punto a cero cuando solo cambia la posición.
        assert_eq!(cursor.read(&meta([1, 0, 60, 40, 0, 0, 0], None)), None);
        assert_eq!(cursor.corner(), Some((57, 38)));
        // Fuera de esta pantalla.
        cursor.read(&meta([0; 7], None));
        assert_eq!(cursor.corner(), None);
        cursor.read(&meta([1, 0, 10, 10, 0, 0, 0], None));
        assert_eq!(cursor.corner(), Some((7, 8)));
    }

    #[test]
    fn un_dibujo_vacio_lo_oculta_hasta_el_siguiente() {
        let mut cursor = Cursor::default();
        cursor.read(&meta([1, 0, 9, 9, 0, 0, 28], Some(([0; 5], &[]))));
        assert_eq!(cursor.corner(), None);
        cursor.read(&meta([1, 0, 8, 9, 0, 0, 0], None));
        assert_eq!(cursor.corner(), None);
        let pixel = [1, 2, 3, 255];
        let drawn = meta([1, 0, 8, 9, 0, 0, 28], Some(([RGBA, 1, 1, 4, 20], &pixel)));
        assert!(cursor.read(&drawn).is_some());
        assert_eq!(cursor.corner(), Some((8, 9)));
    }

    #[test]
    fn lo_que_no_cuadra_deja_el_dibujo_anterior() {
        let pixels = [0; 64];
        for bitmap in [
            [RGBA, 4, 4, 15, 20],
            [RGBA, 4, 4, -16, 20],
            [RGBA, 4, 5, 16, 20],
            [RGBA, 4, 4, 16, 21],
            [RGBA, 5000, 1, 20_000, 20],
            [RGBA, -1, -1, 16, 20],
            [999, 4, 4, 16, 20],
        ] {
            let mut cursor = Cursor::default();
            let bad = meta([1, 0, 5, 5, 1, 1, 28], Some((bitmap, &pixels)));
            assert_eq!(cursor.read(&bad), None, "{bitmap:?}");
            assert_eq!(cursor.corner(), Some((5, 5)), "{bitmap:?}");
        }
    }

    proptest! {
        #[test]
        fn nada_de_lo_que_llegue_lo_rompe(
            fields in prop::array::uniform7(any::<i32>()),
            offset in 0..64_i32,
            bitmap in prop::array::uniform5(prop_oneof![any::<i32>(), 0..40_i32]),
            pixels in prop::collection::vec(any::<u8>(), 0..256),
            cut in 0..320_usize,
        ) {
            let mut fields = fields;
            fields[6] = offset;
            let mut bytes = meta(fields, Some((bitmap, &pixels)));
            bytes.truncate(cut);
            let mut cursor = Cursor::default();
            cursor.read(&bytes);
            cursor.corner();
        }
    }
}
