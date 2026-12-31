use std::{
    fs::{self, File, TryLockError},
    path::Path,
};

const FILE: &str = "abierta.bloqueo";

/// Si se puede abrir la aplicación con esos datos.
#[derive(Debug)]
pub enum Reservation {
    /// Vale mientras exista el archivo. Falta si no se pudo comprobar: eso no impide
    /// usar la aplicación.
    Free(Option<File>),
    /// Ya hay otra abierta.
    Taken,
}

/// Reserva la carpeta de configuración. El sistema la libera aunque el programa muera.
pub fn reserve(dir: &Path) -> Reservation {
    let open = || {
        fs::create_dir_all(dir)?;
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(FILE))
    };
    let Ok(file) = open() else {
        return Reservation::Free(None);
    };
    match file.try_lock() {
        Ok(()) => Reservation::Free(Some(file)),
        Err(TryLockError::WouldBlock) => Reservation::Taken,
        Err(TryLockError::Error(_)) => Reservation::Free(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_una_por_carpeta() {
        let dir = std::env::temp_dir().join(format!("sharedesktop-unica-{}", std::process::id()));
        let first = reserve(&dir.join("a"));
        assert!(matches!(first, Reservation::Free(Some(_))));
        assert!(matches!(reserve(&dir.join("a")), Reservation::Taken));
        let other = reserve(&dir.join("b"));
        assert!(matches!(other, Reservation::Free(Some(_))));
        drop(first);
        let again = reserve(&dir.join("a"));
        assert!(matches!(again, Reservation::Free(Some(_))));
        drop((other, again));
        fs::remove_dir_all(dir).unwrap();
    }
}
