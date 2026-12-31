use crate::{
    I420Frame, VideoError,
    color::{BgraView, bgra_to_i420},
};

/// Cómo cambia un píxel de la pantalla bajo el puntero. Colores en orden B, G, R.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPixel {
    /// Se funde según la opacidad: 0 no cambia nada y 255 lo tapa.
    Blend([u8; 3], u8),
    /// Se combina con XOR, para que contraste con cualquier fondo.
    Xor([u8; 3]),
}

impl PointerPixel {
    fn apply(self, screen: &mut [u8]) {
        match self {
            Self::Blend(color, alpha) => {
                let alpha = u32::from(alpha);
                for (screen, color) in screen.iter_mut().zip(color) {
                    let mixed = u32::from(color) * alpha + u32::from(*screen) * (255 - alpha);
                    *screen = ((mixed + 127) / 255) as u8;
                }
            }
            Self::Xor(color) => {
                for (screen, color) in screen.iter_mut().zip(color) {
                    *screen ^= color;
                }
            }
        }
    }
}

/// Forma del puntero del ratón.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    width: usize,
    pixels: Vec<PointerPixel>,
}

impl Pointer {
    /// `None` si los píxeles no forman filas completas.
    pub fn new(width: usize, pixels: Vec<PointerPixel>) -> Option<Self> {
        (width > 0 && !pixels.is_empty() && pixels.len().is_multiple_of(width))
            .then_some(Self { width, pixels })
    }

    fn height(&self) -> usize {
        self.pixels.len() / self.width
    }
}

/// Zona de la imagen, con límites pares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

/// Guarda la imagen convertida y mantiene el puntero dibujado encima.
///
/// La pantalla original no se modifica: al mover el puntero solo se convierten
/// de nuevo la zona que deja y la que ocupa.
#[derive(Debug)]
pub struct Compositor {
    frame: I420Frame,
    pointer: Option<Pointer>,
    /// Esquina superior izquierda del puntero, o `None` si no se ve.
    position: Option<(i32, i32)>,
    /// Zona donde está dibujado ahora.
    drawn: Option<Area>,
    patch: Vec<u8>,
}

impl Compositor {
    pub fn new(width: usize, height: usize) -> Result<Self, VideoError> {
        Ok(Self {
            frame: I420Frame::new(width, height)?,
            pointer: None,
            position: None,
            drawn: None,
            patch: Vec::new(),
        })
    }

    pub fn image(&self) -> &I420Frame {
        &self.frame
    }

    pub fn set_pointer(&mut self, pointer: Pointer) {
        self.pointer = Some(pointer);
    }

    pub fn set_position(&mut self, position: Option<(i32, i32)>) {
        self.position = position;
    }

    /// Borra la imagen y el puntero dibujado.
    pub fn clear(&mut self) {
        self.frame.clear();
        self.drawn = None;
    }

    /// Convierte la pantalla completa y dibuja el puntero.
    pub fn draw_screen(&mut self, screen: &BgraView<'_>) {
        bgra_to_i420(screen, &mut self.frame, (0, 0));
        self.drawn = None;
        self.draw_pointer(screen);
    }

    /// Actualiza solo el puntero. Devuelve `false` si la imagen no cambió.
    pub fn move_pointer(&mut self, screen: &BgraView<'_>) -> bool {
        let old = self.drawn.take();
        if let Some(area) = old {
            self.convert(screen, area, None);
        }
        self.draw_pointer(screen);
        old.is_some() || self.drawn.is_some()
    }

    fn draw_pointer(&mut self, screen: &BgraView<'_>) {
        let Some(position) = self.position else {
            return;
        };
        let Some(pointer) = self.pointer.take() else {
            return;
        };
        self.drawn = self.area(&pointer, position);
        if let Some(area) = self.drawn {
            self.convert(screen, area, Some((&pointer, position)));
        }
        self.pointer = Some(pointer);
    }

    /// Zona que ocupa el puntero, ampliada a límites pares porque cada muestra
    /// de color cubre un bloque de 2x2.
    fn area(&self, pointer: &Pointer, (x, y): (i32, i32)) -> Option<Area> {
        let range = |start: i32, len: usize, limit: usize| {
            let start = i64::from(start);
            let limit = limit as i64;
            let end = start.saturating_add(len as i64).clamp(0, limit);
            let start = start.clamp(0, limit);
            (start < end).then_some((start as usize / 2 * 2, (end as usize).next_multiple_of(2)))
        };
        let (left, right) = range(x, pointer.width, self.frame.width())?;
        let (top, bottom) = range(y, pointer.height(), self.frame.height())?;
        Some(Area {
            left,
            top,
            right,
            bottom,
        })
    }

    /// Convierte una zona de la pantalla, con el puntero encima si se indica.
    fn convert(&mut self, screen: &BgraView<'_>, area: Area, over: Option<(&Pointer, (i32, i32))>) {
        let width = area.right - area.left;
        self.patch.clear();
        for y in area.top..area.bottom {
            let Some(row) = screen.row(y, area.left, width) else {
                return;
            };
            self.patch.extend_from_slice(row);
        }
        if let Some((pointer, (left, top))) = over {
            for (index, pixel) in pointer.pixels.iter().enumerate() {
                let x = i64::from(left) + (index % pointer.width) as i64 - area.left as i64;
                let y = i64::from(top) + (index / pointer.width) as i64 - area.top as i64;
                let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                    continue;
                };
                if x < width
                    && let Some(screen) = self.patch.get_mut((y * width + x) * 4..)
                    && let Some(screen) = screen.get_mut(..3)
                {
                    pixel.apply(screen);
                }
            }
        }
        if let Some(patch) = BgraView::new(&self.patch, width * 4, width, area.bottom - area.top) {
            bgra_to_i420(&patch, &mut self.frame, (area.left, area.top));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 64;

    fn screen() -> Vec<u8> {
        (0..SIDE * SIDE)
            .flat_map(|index| {
                let (x, y) = (index % SIDE, index / SIDE);
                [(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255]
            })
            .collect()
    }

    fn view(data: &[u8]) -> BgraView<'_> {
        BgraView::new(data, SIDE * 4, SIDE, SIDE).unwrap()
    }

    /// Aplica el puntero a toda la pantalla y la convierte entera.
    fn reference(data: &[u8], pointer: &Pointer, (left, top): (i32, i32)) -> I420Frame {
        let mut data = data.to_vec();
        for (index, pixel) in pointer.pixels.iter().enumerate() {
            let x = left.saturating_add((index % pointer.width) as i32);
            let y = top.saturating_add((index / pointer.width) as i32);
            if (0..SIDE as i32).contains(&x) && (0..SIDE as i32).contains(&y) {
                let start = (y as usize * SIDE + x as usize) * 4;
                pixel.apply(&mut data[start..start + 3]);
            }
        }
        let mut frame = I420Frame::new(SIDE, SIDE).unwrap();
        bgra_to_i420(&view(&data), &mut frame, (0, 0));
        frame
    }

    fn pointer() -> Pointer {
        let pixels = (0..9 * 11)
            .map(|index| match index % 4 {
                0 => PointerPixel::Blend([0, 0, 0], 0),
                1 => PointerPixel::Blend([255, 255, 255], 255),
                2 => PointerPixel::Blend([10, 200, 90], 128),
                _ => PointerPixel::Xor([255, 255, 255]),
            })
            .collect();
        Pointer::new(9, pixels).unwrap()
    }

    #[test]
    fn mezcla_de_cada_tipo() {
        let apply = |pixel: PointerPixel| {
            let mut screen = [10, 100, 200];
            pixel.apply(&mut screen);
            screen
        };
        assert_eq!(apply(PointerPixel::Blend([1, 2, 3], 0)), [10, 100, 200]);
        assert_eq!(apply(PointerPixel::Blend([1, 2, 3], 255)), [1, 2, 3]);
        assert_eq!(apply(PointerPixel::Blend([210, 0, 0], 128))[0], 110);
        assert_eq!(apply(PointerPixel::Xor([255, 0, 255])), [245, 100, 55]);
    }

    /// Mover el puntero debe dar lo mismo que convertir la pantalla entera: no
    /// deja rastro, tampoco en posiciones impares ni en los bordes.
    #[test]
    fn mover_equivale_a_convertir_todo() {
        let data = screen();
        let pointer = pointer();
        let mut compositor = Compositor::new(SIDE, SIDE).unwrap();
        compositor.set_pointer(pointer.clone());
        compositor.draw_screen(&view(&data));
        for position in [
            (10, 10),
            (11, 13),
            (-4, -5),
            (60, 59),
            (63, 63),
            (-9, 0),
            (64, 0),
            (i32::MIN, i32::MAX),
            (30, 31),
        ] {
            compositor.set_position(Some(position));
            compositor.move_pointer(&view(&data));
            assert_eq!(
                compositor.image(),
                &reference(&data, &pointer, position),
                "{position:?}"
            );
        }
        compositor.set_position(None);
        assert!(compositor.move_pointer(&view(&data)));
        assert!(!compositor.move_pointer(&view(&data)));
        let mut clean = I420Frame::new(SIDE, SIDE).unwrap();
        bgra_to_i420(&view(&data), &mut clean, (0, 0));
        assert_eq!(compositor.image(), &clean);
    }

    #[test]
    fn formas_no_validas() {
        assert!(Pointer::new(0, vec![PointerPixel::Xor([0; 3])]).is_none());
        assert!(Pointer::new(2, vec![PointerPixel::Xor([0; 3]); 3]).is_none());
        assert!(Pointer::new(2, Vec::new()).is_none());
    }
}
