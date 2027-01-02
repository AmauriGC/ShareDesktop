//! Qué se negocia con PipeWire y comprobación de lo que llega.

use std::{io, ops::Range};

use pipewire::spa::{
    buffer::DataType,
    param::{
        ParamType,
        format::{FormatProperties, MediaSubtype, MediaType},
        video::{VideoFormat, VideoInfoRaw},
    },
    pod::{ChoiceValue, Object, Property, Value, object, property, serialize::PodSerializer},
    sys,
    utils::{Choice, ChoiceEnum, ChoiceFlags, Fraction, Id, Rectangle, SpaTypes},
};

use crate::cursor::{BITMAP_BYTES, CURSOR_BYTES, MAX_SIDE};

const MIN_SCREEN: u32 = 64;
const MAX_SCREEN: u32 = 16384;

/// Formatos que se aceptan, ya serializados. Sin modificadores, para recibir memoria
/// compartida y no DMA-BUF. Con `new_screen`, GNOME crea una pantalla de ese tamaño.
pub fn offer(new_screen: Option<(u32, u32)>) -> Result<Vec<u8>, String> {
    let side = |width, height| Rectangle { width, height };
    let size = match new_screen {
        // Valor fijo: con un rango, GNOME podría elegir otro.
        Some((width, height)) => {
            property!(FormatProperties::VideoSize, Rectangle, side(width, height))
        }
        None => property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            side(1920, 1080),
            side(MIN_SCREEN, MIN_SCREEN),
            side(MAX_SCREEN, MAX_SCREEN)
        ),
    };
    serialize(object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA
        ),
        size,
        // 0/1: llegan cuando algo cambia, no a ritmo fijo. Sin `maxFramerate`, el límite
        // es la frecuencia de la pantalla; en una nueva, GNOME pone 60.
        property!(
            FormatProperties::VideoFramerate,
            Fraction,
            Fraction { num: 0, denom: 1 }
        ),
    ))
}

/// Lo que se pide una vez acordado el formato: memoria compartida, hora y cursor.
pub fn replies() -> Result<[Vec<u8>; 3], String> {
    let kinds = 1 << DataType::MemFd.as_raw();
    let buffers = object!(
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        Property::new(
            sys::SPA_PARAM_BUFFERS_dataType,
            Value::Choice(ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Flags {
                    default: kinds,
                    flags: vec![kinds],
                },
            ))),
        ),
    );
    let header = bytes(size_of::<sys::spa_meta_header>());
    let drawing = |side: usize| bytes(CURSOR_BYTES + BITMAP_BYTES + side * side * 4);
    Ok([
        serialize(buffers)?,
        serialize(meta(sys::SPA_META_Header, Value::Int(header)))?,
        serialize(meta(
            sys::SPA_META_Cursor,
            Value::Choice(ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Range {
                    default: drawing(64),
                    min: drawing(1),
                    max: drawing(MAX_SIDE),
                },
            ))),
        ))?,
    ])
}

fn bytes(size: usize) -> i32 {
    i32::try_from(size).unwrap_or(i32::MAX)
}

fn meta(kind: u32, size: Value) -> Object {
    object!(
        SpaTypes::ObjectParamMeta,
        ParamType::Meta,
        Property::new(sys::SPA_PARAM_META_type, Value::Id(Id(kind))),
        Property::new(sys::SPA_PARAM_META_size, size),
    )
}

fn serialize(object: Object) -> Result<Vec<u8>, String> {
    let out = io::Cursor::new(Vec::new());
    let (out, _) = PodSerializer::serialize(out, &Value::Object(object))
        .map_err(|error| format!("no se pudo preparar el formato: {error:?}"))?;
    Ok(out.into_inner())
}

/// Tamaño de las imágenes, si el formato acordado es de los pedidos.
pub fn accepted_size(format: &VideoInfoRaw) -> Option<(u32, u32)> {
    let Rectangle { width, height } = format.size();
    let sides = MIN_SCREEN..=MAX_SCREEN;
    ([VideoFormat::BGRx, VideoFormat::BGRA].contains(&format.format())
        && sides.contains(&width)
        && sides.contains(&height))
    .then_some((width, height))
}

/// Dónde dice otro proceso que está la imagen dentro de su memoria.
#[derive(Debug, Clone, Copy)]
pub struct Claimed {
    pub offset: u32,
    pub size: u32,
    pub stride: i32,
}

impl Claimed {
    /// Bytes que ocupa la imagen y lo que mide cada fila. `None` si no cabe entera en la
    /// memoria disponible.
    pub fn check(
        self,
        (width, height): (u32, u32),
        available: usize,
    ) -> Option<(Range<usize>, usize)> {
        let to_usize = |value: u32| usize::try_from(value).ok();
        let stride = usize::try_from(self.stride).ok()?;
        let row = to_usize(width)?.checked_mul(4)?;
        let rows = to_usize(height)?.checked_sub(1)?;
        let needed = stride.checked_mul(rows)?.checked_add(row)?;
        let start = to_usize(self.offset)?;
        let end = start.checked_add(needed)?;
        (stride >= row && needed <= to_usize(self.size)? && end <= available)
            .then_some((start..end, stride))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use sharedesktop_video::color::BgraView;

    use super::*;

    #[test]
    fn solo_pasa_una_imagen_entera() {
        let size = (1920, 1080);
        let good = Claimed {
            offset: 0,
            size: 1920 * 4 * 1080,
            stride: 1920 * 4,
        };
        let memory = 1920 * 4 * 1080;
        assert_eq!(good.check(size, memory), Some((0..memory, 7680)));
        for bad in [
            Claimed { offset: 1, ..good },
            Claimed {
                offset: u32::MAX,
                ..good
            },
            Claimed {
                stride: 7679,
                ..good
            },
            Claimed {
                stride: 7681,
                ..good
            },
            Claimed {
                stride: -7680,
                ..good
            },
            Claimed { stride: 0, ..good },
            Claimed { size: 0, ..good },
            Claimed {
                size: good.size - 1,
                ..good
            },
        ] {
            assert_eq!(bad.check(size, memory), None, "{bad:?}");
        }
        assert_eq!(good.check(size, memory - 1), None);
        assert_eq!(good.check((0, 0), memory), None);
    }

    #[test]
    fn solo_se_aceptan_los_formatos_y_tamanos_pedidos() {
        let size = |format, width, height| {
            let mut info = VideoInfoRaw::new();
            info.set_format(format);
            info.set_size(Rectangle { width, height });
            accepted_size(&info)
        };
        assert_eq!(size(VideoFormat::BGRx, 1920, 1080), Some((1920, 1080)));
        assert_eq!(size(VideoFormat::BGRA, 64, 16384), Some((64, 16384)));
        assert_eq!(size(VideoFormat::RGB, 1920, 1080), None);
        assert_eq!(size(VideoFormat::BGRx, 0, 0), None);
        assert_eq!(size(VideoFormat::BGRx, 1920, 16385), None);
    }

    proptest! {
        #[test]
        fn lo_que_pasa_siempre_se_puede_leer(
            width in 0..40_u32,
            height in 0..40_u32,
            offset in prop_oneof![0..64_u32, any::<u32>()],
            size in prop_oneof![0..8192_u32, any::<u32>()],
            stride in prop_oneof![0..200_i32, any::<i32>()],
            available in 0..8192_usize,
        ) {
            let claimed = Claimed { offset, size, stride };
            if let Some((range, stride)) = claimed.check((width, height), available) {
                let memory = vec![0; available];
                let pixels = memory.get(range).unwrap();
                prop_assert!(
                    BgraView::new(pixels, stride, width as usize, height as usize).is_some()
                );
            }
        }
    }
}
