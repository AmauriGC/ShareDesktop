use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoError {
    /// Medidas impares o fuera de los límites.
    InvalidSize {
        width: usize,
        height: usize,
    },
    /// La imagen no tiene las medidas acordadas.
    WrongSize {
        expected: (usize, usize),
        actual: (usize, usize),
    },
    Codec(String),
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize { width, height } => {
                write!(f, "tamaño de video no admitido: {width}x{height}")
            }
            Self::WrongSize { expected, actual } => write!(
                f,
                "la imagen mide {}x{} y se esperaba {}x{}",
                actual.0, actual.1, expected.0, expected.1
            ),
            Self::Codec(message) => write!(f, "error del códec: {message}"),
        }
    }
}

impl std::error::Error for VideoError {}
