//! Lo que depende de cómo se instaló la aplicación.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const LICENSES: &str = "LICENCIAS.txt";
const MAX_LICENSES_BYTES: u64 = 4 * 1024 * 1024;
const REPLACED: &str = "ShareDesktop se actualizó o se quitó mientras estaba abierta. \
                        Ciérrala y vuelve a abrirla";

/// Los avisos de licencia que trae el paquete. `program` es la propia aplicación.
pub fn licenses(program: &Path) -> Result<String, String> {
    let path = licenses_path(program).ok_or("no se encontró la carpeta de la aplicación")?;
    let file = File::open(path).map_err(
        |_| "los avisos de licencia solo vienen en los paquetes, y este programa se compiló aparte",
    )?;
    let mut text = String::new();
    let read = file
        .take(MAX_LICENSES_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| format!("no se pudieron leer los avisos de licencia: {error}"))?;
    if read as u64 > MAX_LICENSES_BYTES {
        return Err("el archivo de licencias es demasiado grande".into());
    }
    Ok(text)
}

/// En Windows, junto al programa. En Linux, de `/usr/bin` a `/usr/share/sharedesktop`.
fn licenses_path(program: &Path) -> Option<PathBuf> {
    let dir = program.parent()?;
    if cfg!(windows) {
        return Some(dir.join(LICENSES));
    }
    Some(dir.parent()?.join("share/sharedesktop").join(LICENSES))
}

/// En Linux un paquete se actualiza con la aplicación abierta. La antigua lanzaría
/// programas de otra versión.
pub(crate) fn check_not_replaced() -> Result<(), String> {
    match std::env::current_exe() {
        Ok(own) if was_replaced(&own) => Err(REPLACED.into()),
        _ => Ok(()),
    }
}

/// Linux añade esto a la ruta de un programa cuyo archivo ya no está.
fn was_replaced(own: &Path) -> bool {
    cfg!(target_os = "linux") && own.to_string_lossy().ends_with(" (deleted)") && !own.exists()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sharedesktop-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("share/sharedesktop")).unwrap();
        dir
    }

    #[test]
    fn lee_los_avisos_del_paquete_con_un_limite() {
        let dir = folder("licencias");
        let program = dir.join("bin/sharedesktop");
        assert!(licenses(&program).unwrap_err().contains("paquetes"));

        let path = licenses_path(&program).unwrap();
        fs::write(&path, "MIT <b>texto</b>").unwrap();
        assert_eq!(licenses(&program).unwrap(), "MIT <b>texto</b>");

        let file = File::create(&path).unwrap();
        file.set_len(MAX_LICENSES_BYTES + 1).unwrap();
        assert!(licenses(&program).unwrap_err().contains("grande"));
        drop(file);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sabe_si_la_sustituyeron() {
        assert!(check_not_replaced().is_ok());
        let gone = Path::new("/usr/bin/sharedesktop-no-existe (deleted)");
        assert_eq!(was_replaced(gone), cfg!(target_os = "linux"));
        assert!(!was_replaced(Path::new("/usr/bin/sharedesktop-no-existe")));
    }
}
