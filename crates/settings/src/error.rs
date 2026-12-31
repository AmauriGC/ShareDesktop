use std::{fmt, io, path::PathBuf};

#[derive(Debug)]
pub enum SettingsError {
    Io {
        path: PathBuf,
        error: io::Error,
    },
    /// Lo guardó una versión más nueva: escribirlo perdería lo que no se entiende.
    Newer(PathBuf),
    /// El tema importado no es válido.
    Theme(String),
    NoConfigDir,
    Format(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, error } => write!(f, "no se pudo usar {}: {error}", path.display()),
            Self::Newer(path) => write!(
                f,
                "{} es de una versión más nueva de ShareDesktop y no se modifica; actualiza este \
                 equipo",
                path.display()
            ),
            Self::Theme(reason) => write!(f, "el tema no es válido: {reason}"),
            Self::NoConfigDir => write!(f, "no se encontró la carpeta de configuración"),
            Self::Format(reason) => write!(f, "no se pudo preparar la configuración: {reason}"),
        }
    }
}

impl std::error::Error for SettingsError {}
