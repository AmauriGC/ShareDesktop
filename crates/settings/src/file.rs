use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use toml::{Table, Value};

use crate::{Settings, SettingsError, VERSION};

const FILE_NAME: &str = "configuracion.toml";
/// Un archivo mayor no lo escribió este programa.
const MAX_BYTES: u64 = 1024 * 1024;

/// Pasa de la versión `n` a la `n + 1`, siendo `n` la posición más uno.
type Migration = fn(&mut Table);
const MIGRATIONS: &[Migration] = &[];

/// El archivo de configuración y lo último que se leyó de él.
#[derive(Debug)]
pub struct SettingsFile {
    path: PathBuf,
    /// Incluye lo que esta versión no conoce, para volver a escribirlo.
    table: Table,
    /// Es de una versión más nueva: no se sobrescribe.
    newer: bool,
}

/// Resultado de abrir la configuración. Abrir nunca falla por su contenido.
#[derive(Debug)]
pub struct Loaded {
    pub file: SettingsFile,
    pub settings: Settings,
    /// Lo que conviene contarle al usuario.
    pub warnings: Vec<String>,
}

impl SettingsFile {
    /// Abre la configuración de `dir`. Si no existe, empieza con los valores por
    /// defecto y no escribe nada.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Loaded, SettingsError> {
        Self::open_with(dir.into(), VERSION, MIGRATIONS)
    }

    fn open_with(
        dir: PathBuf,
        current: u32,
        migrations: &[Migration],
    ) -> Result<Loaded, SettingsError> {
        let path = dir.join(FILE_NAME);
        let mut warnings = Vec::new();
        let mut table = match read(&path)? {
            Contents::Missing => Table::new(),
            Contents::Damaged => {
                let copy = set_aside(&path)?;
                warnings.push(format!(
                    "La configuración estaba dañada. Se empezó con los valores por defecto y la \
                     anterior quedó en {}",
                    copy.display()
                ));
                Table::new()
            }
            Contents::Table(table) => table,
        };
        let version = version(&table).unwrap_or(current);
        let newer = version > current;
        if newer {
            warnings.push(
                "La configuración es de una versión más nueva de ShareDesktop. Se usa lo que se \
                 entiende y los cambios no se guardarán"
                    .into(),
            );
        }
        if version < current {
            // La copia va antes: si la migración tuviera un error, no se pierde nada.
            let copy = path.with_extension(format!("v{version}.toml"));
            fs::copy(&path, &copy).map_err(|error| failed(&copy, error))?;
            let steps = migrations.iter().skip(version as usize - 1);
            for (step, migrate) in (version..current).zip(steps) {
                migrate(&mut table);
                table.insert("version".into(), i64::from(step + 1).into());
            }
            write_whole(&path, &text(&table)?)?;
        }
        let mut problems = Vec::new();
        let settings = Settings::read(&table, &mut problems);
        warnings.extend(
            problems
                .into_iter()
                .map(|problem| format!("{problem}: se usa el valor por defecto")),
        );
        Ok(Loaded {
            file: Self { path, table, newer },
            settings,
            warnings,
        })
    }

    pub fn save(&mut self, settings: &Settings) -> Result<(), SettingsError> {
        if self.newer {
            return Err(SettingsError::Newer(self.path.clone()));
        }
        let mut table = self.table.clone();
        settings.write(&mut table);
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|error| failed(dir, error))?;
        }
        write_whole(&self.path, &text(&table)?)?;
        self.table = table;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Carpeta de configuración de ShareDesktop para el usuario actual.
pub fn config_dir() -> Result<PathBuf, SettingsError> {
    let from_env = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(windows) {
        return from_env("APPDATA")
            .map(|dir| dir.join("ShareDesktop"))
            .ok_or(SettingsError::NoConfigDir);
    }
    from_env("XDG_CONFIG_HOME")
        .or_else(|| from_env("HOME").map(|home| home.join(".config")))
        .map(|dir| dir.join("sharedesktop"))
        .ok_or(SettingsError::NoConfigDir)
}

enum Contents {
    Missing,
    Damaged,
    Table(Table),
}

fn read(path: &Path) -> Result<Contents, SettingsError> {
    match fs::metadata(path) {
        Ok(data) if data.len() > MAX_BYTES => return Ok(Contents::Damaged),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Contents::Missing),
        Err(error) => return Err(failed(path, error)),
    }
    let bytes = fs::read(path).map_err(|error| failed(path, error))?;
    let table = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| text.parse::<Table>().ok())
        .filter(|table| version(table).is_some());
    Ok(table.map_or(Contents::Damaged, Contents::Table))
}

/// Empieza en 1. Sin ella no se sabe qué se está leyendo.
fn version(table: &Table) -> Option<u32> {
    let version = table.get("version").and_then(Value::as_integer)?;
    u32::try_from(version).ok().filter(|&version| version > 0)
}

/// Aparta un archivo dañado sin borrar los que ya se hubieran apartado.
fn set_aside(path: &Path) -> Result<PathBuf, SettingsError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let mut copy = path.with_extension(format!("danada-{seconds}.toml"));
    let mut attempt = 1;
    while copy.exists() {
        copy = path.with_extension(format!("danada-{seconds}-{attempt}.toml"));
        attempt += 1;
    }
    fs::rename(path, &copy).map_err(|error| failed(&copy, error))?;
    Ok(copy)
}

fn text(table: &Table) -> Result<String, SettingsError> {
    toml::to_string(table).map_err(|error| SettingsError::Format(error.to_string()))
}

/// Escribe en un archivo aparte y luego reemplaza al anterior: un corte a mitad deja
/// el anterior entero.
fn write_whole(path: &Path, contents: &str) -> Result<(), SettingsError> {
    let temporary = path.with_extension("tmp");
    let write = || {
        let mut file = File::create(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    };
    write().map_err(|error| failed(path, error))
}

fn failed(path: &Path, error: io::Error) -> SettingsError {
    SettingsError::Io {
        path: path.into(),
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = env::temp_dir().join("sharedesktop-settings").join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migra_paso_a_paso_y_guarda_una_copia() {
        const STEPS: &[Migration] = &[
            // De 1 a 2: `velocidad` pasa a llamarse `mbps`, dentro de `imagen`.
            |table| {
                if let Some(value) = table.remove("velocidad") {
                    let image = Table::from_iter([("mbps".to_string(), value)]);
                    table.insert("imagen".into(), Value::Table(image));
                }
            },
            // De 2 a 3: los Mbps propios necesitan la calidad personalizada.
            |table| {
                if let Some(Value::Table(image)) = table.get_mut("imagen") {
                    image.insert("calidad".into(), "personalizada".into());
                }
            },
        ];
        let dir = dir("migra");
        let old = "version = 1\nvelocidad = 35\nextra = 'se conserva'\n";
        fs::write(dir.join(FILE_NAME), old).unwrap();
        let loaded = SettingsFile::open_with(dir.clone(), 3, STEPS).unwrap();
        assert_eq!(loaded.settings.image.mbps(), 35);
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        let copy = fs::read_to_string(dir.join("configuracion.v1.toml")).unwrap();
        assert_eq!(copy, old);
        let new = fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        assert!(
            new.contains("version = 3") && new.contains("se conserva"),
            "{new}"
        );
        assert!(!new.contains("velocidad"));

        // Desde la 2 solo se da el segundo paso.
        fs::write(dir.join(FILE_NAME), "version = 2\n[imagen]\nmbps = 25\n").unwrap();
        let loaded = SettingsFile::open_with(dir, 3, STEPS).unwrap();
        assert_eq!(loaded.settings.image.mbps(), 25);
    }

    #[test]
    fn hay_una_migracion_por_cada_version() {
        assert_eq!(MIGRATIONS.len() + 1, VERSION as usize);
    }
}
