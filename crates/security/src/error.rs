use std::{fmt, io, path::PathBuf};

/// Ningún mensaje incluye códigos ni claves.
#[derive(Debug)]
pub enum SecurityError {
    Io {
        path: PathBuf,
        error: io::Error,
    },
    /// No se sabe en qué carpeta guardar los datos.
    NoDataDir,
    Damaged(PathBuf),
    /// Lo escribió una versión posterior.
    Newer(PathBuf),
    /// Otros usuarios del equipo pueden leer la clave.
    Exposed(PathBuf),
    /// Hay equipos emparejados, pero falta la clave con la que se emparejaron.
    MissingIdentity(PathBuf),
    /// No hay un equipo con esa huella, o hay varios.
    NoSuchPeer,
    /// Fallo del sistema al generar azar o claves.
    Crypto,
    InvalidCode,
    /// El otro equipo envió algo que no es un intercambio válido.
    InvalidExchange,
}

impl fmt::Display for SecurityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, error } => write!(f, "no se pudo usar {}: {error}", path.display()),
            Self::NoDataDir => write!(f, "no se encontró la carpeta de datos del usuario"),
            Self::Damaged(path) => write!(
                f,
                "{} está dañado. Bórralo para empezar de cero; tendrás que emparejar de nuevo",
                path.display()
            ),
            Self::Newer(path) => write!(
                f,
                "{} es de una versión más nueva de ShareDesktop; actualiza este programa",
                path.display()
            ),
            Self::Exposed(path) => write!(
                f,
                "otros usuarios pueden leer {}. Corrígelo con: chmod 600 y la ruta del archivo",
                path.display()
            ),
            Self::MissingIdentity(path) => write!(
                f,
                "hay equipos emparejados, pero falta la clave de este equipo. Recupérala o borra {} \
                 para empezar de cero",
                path.display()
            ),
            Self::NoSuchPeer => write!(
                f,
                "ningún equipo, o más de uno, coincide con esa huella; mira --listar-equipos"
            ),
            Self::Crypto => write!(f, "el sistema no pudo generar claves"),
            Self::InvalidCode => write!(f, "el código debe tener 6 dígitos"),
            Self::InvalidExchange => write!(f, "el intercambio de emparejamiento no es válido"),
        }
    }
}

impl std::error::Error for SecurityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { error, .. } => Some(error),
            _ => None,
        }
    }
}
