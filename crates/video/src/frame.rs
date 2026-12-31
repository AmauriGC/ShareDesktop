use crate::VideoError;

/// Límite de resolución de OpenH264.
pub const MAX_WIDTH: usize = 3840;
pub const MAX_HEIGHT: usize = 2160;
pub const MIN_SIDE: usize = 64;

/// Comprueba las medidas antes de reservar memoria. I420 necesita lados pares.
pub fn check_size(width: usize, height: usize) -> Result<(), VideoError> {
    let valid = (MIN_SIDE..=MAX_WIDTH).contains(&width)
        && (MIN_SIDE..=MAX_HEIGHT).contains(&height)
        && width.is_multiple_of(2)
        && height.is_multiple_of(2);
    if valid {
        Ok(())
    } else {
        Err(VideoError::InvalidSize { width, height })
    }
}

/// Imagen I420: luz completa y color a la mitad de resolución, sin relleno.
///
/// El valor por defecto está vacío y sirve como búfer para reutilizar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct I420Frame {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct Planes<'a> {
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
}

#[derive(Debug)]
pub struct PlanesMut<'a> {
    pub y: &'a mut [u8],
    pub u: &'a mut [u8],
    pub v: &'a mut [u8],
}

impl I420Frame {
    pub fn new(width: usize, height: usize) -> Result<Self, VideoError> {
        let mut frame = Self::default();
        frame.resize(width, height)?;
        Ok(frame)
    }

    /// Cambia las medidas y conserva la memoria ya reservada.
    pub fn resize(&mut self, width: usize, height: usize) -> Result<(), VideoError> {
        check_size(width, height)?;
        self.data.resize(width * height * 3 / 2, 0);
        self.width = width;
        self.height = height;
        Ok(())
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn planes(&self) -> Planes<'_> {
        let luma = self.width * self.height;
        let (y, color) = self.data.split_at(luma);
        let (u, v) = color.split_at(luma / 4);
        Planes { y, u, v }
    }

    pub fn planes_mut(&mut self) -> PlanesMut<'_> {
        let luma = self.width * self.height;
        let (y, color) = self.data.split_at_mut(luma);
        let (u, v) = color.split_at_mut(luma / 4);
        PlanesMut { y, u, v }
    }

    /// Deja la imagen en negro.
    pub fn clear(&mut self) {
        let planes = self.planes_mut();
        planes.y.fill(16);
        planes.u.fill(128);
        planes.v.fill(128);
    }

    /// Copia otra imagen sin reservar memoria si ya cabe.
    pub fn copy_from(&mut self, other: &Self) {
        self.width = other.width;
        self.height = other.height;
        self.data.clone_from(&other.data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medidas_no_validas() {
        for (width, height) in [
            (0, 0),
            (62, 64),
            (641, 480),
            (640, 481),
            (3842, 2160),
            (3840, 2162),
            (usize::MAX - 1, 64),
        ] {
            assert_eq!(
                I420Frame::new(width, height),
                Err(VideoError::InvalidSize { width, height })
            );
        }
        for (width, height) in [(64, 64), (1280, 720), (3840, 2160)] {
            assert_eq!(check_size(width, height), Ok(()));
        }
    }

    #[test]
    fn planos_del_tamano_correcto() {
        let frame = I420Frame::new(320, 180).unwrap();
        let planes = frame.planes();
        assert_eq!(
            (planes.y.len(), planes.u.len(), planes.v.len()),
            (57_600, 14_400, 14_400)
        );
    }
}
