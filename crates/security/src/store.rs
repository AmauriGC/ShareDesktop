use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use zeroize::Zeroizing;

use crate::{
    Fingerprint, Identity, Peer, Permission, SecurityError,
    known::{self, ParseError},
};

const KEY_FILE: &str = "identidad.key";
const PEERS_FILE: &str = "equipos.json";
/// Lo que permite volver a capturar sin otro diálogo del sistema.
/// Un permiso para cada cosa: el de copiar no sirve para la pantalla nueva.
const CAPTURE_FILES: [&str; 2] = ["permiso-pantalla", "permiso-pantalla-nueva"];
/// Uno mayor no lo escribió este programa.
const MAX_CAPTURE_BYTES: u64 = 4096;
const LOCK_FILE: &str = "bloqueo";
/// Mínimo de letras de una huella para olvidar un equipo.
const MIN_PREFIX: usize = 8;

/// Para qué es un permiso de captura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    Copy,
    NewScreen,
}

impl Capture {
    fn file(self) -> &'static str {
        let [copy, new] = CAPTURE_FILES;
        match self {
            Self::Copy => copy,
            Self::NewScreen => new,
        }
    }
}

/// Identidad y equipos conocidos, guardados en una carpeta del usuario.
///
/// La lista se lee del disco en cada consulta: así, olvidar un equipo surte
/// efecto en un host que ya está abierto.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    identity: Identity,
}

impl Store {
    /// Abre la carpeta o la crea con una identidad nueva la primera vez.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, SecurityError> {
        let dir = dir.into();
        create_private_dir(&dir).map_err(|error| failed(&dir, error))?;
        let _lock = lock(&dir)?;
        let key_path = dir.join(KEY_FILE);
        let pkcs8 = match fs::read(&key_path) {
            Ok(pkcs8) => Zeroizing::new(pkcs8),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let peers = dir.join(PEERS_FILE);
                if peers.exists() {
                    return Err(SecurityError::MissingIdentity(peers));
                }
                let pkcs8 = Identity::generate()?;
                write_private(&key_path, &pkcs8)?;
                pkcs8
            }
            Err(error) => return Err(failed(&key_path, error)),
        };
        check_private(&key_path)?;
        let identity = Identity::from_pkcs8(&pkcs8).ok_or(SecurityError::Damaged(key_path))?;
        let store = Self { dir, identity };
        // Un archivo dañado se avisa al empezar, no al llegar una conexión.
        store.peers()?;
        Ok(store)
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn peers(&self) -> Result<Vec<Peer>, SecurityError> {
        let path = self.dir.join(PEERS_FILE);
        let json = match fs::read(&path) {
            Ok(json) => json,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed(&path, error)),
        };
        known::parse(&json).map_err(|error| match error {
            ParseError::Damaged => SecurityError::Damaged(path),
            ParseError::Newer => SecurityError::Newer(path),
        })
    }

    /// El equipo con esa huella, si está emparejado y tiene ese permiso.
    pub fn find(
        &self,
        fingerprint: Fingerprint,
        permission: Permission,
    ) -> Result<Option<Peer>, SecurityError> {
        Ok(self
            .peers()?
            .into_iter()
            .find(|peer| peer.fingerprint == fingerprint && peer.allows(permission)))
    }

    /// Guarda un equipo recién emparejado. Si ya estaba, conserva su otro permiso.
    pub fn add(
        &self,
        fingerprint: Fingerprint,
        name: &str,
        address: Option<String>,
        permission: Permission,
    ) -> Result<(), SecurityError> {
        self.change(|peers| {
            let old = peers
                .iter()
                .position(|peer| peer.fingerprint == fingerprint)
                .map(|index| peers.remove(index));
            let had = |permission| old.as_ref().is_some_and(|peer| peer.allows(permission));
            peers.push(Peer {
                fingerprint,
                name: name.into(),
                paired_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_secs()),
                can_view_us: permission == Permission::CanViewUs || had(Permission::CanViewUs),
                we_can_view: permission == Permission::WeCanView || had(Permission::WeCanView),
                address: address.or_else(|| old.as_ref()?.address.clone()),
            });
            Ok(())
        })
    }

    /// Anota la dirección en la que se encontró un equipo ya conocido.
    pub fn set_address(
        &self,
        fingerprint: Fingerprint,
        address: &str,
    ) -> Result<(), SecurityError> {
        self.change(|peers| {
            if let Some(peer) = peers
                .iter_mut()
                .find(|peer| peer.fingerprint == fingerprint)
            {
                peer.address = Some(address.into());
            }
            Ok(())
        })
    }

    /// Olvida el equipo cuya huella empieza así, y lo devuelve.
    pub fn forget(&self, prefix: &str) -> Result<Peer, SecurityError> {
        let prefix = prefix.replace('-', "").to_lowercase();
        self.change(|peers| {
            let mut matches = peers.iter().enumerate().filter(|(_, peer)| {
                prefix.len() >= MIN_PREFIX && peer.fingerprint.to_hex().starts_with(&prefix)
            });
            let (Some((index, _)), None) = (matches.next(), matches.next()) else {
                return Err(SecurityError::NoSuchPeer);
            };
            Ok(peers.remove(index))
        })
    }

    /// Saca el permiso de captura guardado. Es de un solo uso: aquí deja de existir.
    pub fn take_capture_permission(
        &self,
        what: Capture,
    ) -> Result<Option<Zeroizing<String>>, SecurityError> {
        let _lock = lock(&self.dir)?;
        let path = self.dir.join(what.file());
        let token = match fs::metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed(&path, error)),
            Ok(data) if data.len() > MAX_CAPTURE_BYTES => None,
            Ok(_) => {
                check_private(&path)?;
                // Uno ilegible se descarta: el sistema volverá a preguntar.
                let bytes = Zeroizing::new(fs::read(&path).map_err(|error| failed(&path, error))?);
                let text = std::str::from_utf8(&bytes).ok();
                text.map(|text| Zeroizing::new(text.to_owned()))
            }
        };
        fs::remove_file(&path).map_err(|error| failed(&path, error))?;
        Ok(token.filter(|token| !token.is_empty()))
    }

    pub fn save_capture_permission(&self, what: Capture, token: &str) -> Result<(), SecurityError> {
        let _lock = lock(&self.dir)?;
        write_private(&self.dir.join(what.file()), token.as_bytes())
    }

    /// Olvida los permisos de captura, si había.
    pub fn forget_capture_permissions(&self) -> Result<(), SecurityError> {
        let _lock = lock(&self.dir)?;
        for name in CAPTURE_FILES {
            let path = self.dir.join(name);
            match fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(failed(&path, error));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn has_capture_permission(&self, what: Capture) -> bool {
        self.dir.join(what.file()).exists()
    }

    /// Texto para `--listar-equipos`.
    pub fn describe_peers(&self) -> Result<String, SecurityError> {
        let mut text = format!("Este equipo: {}\n", self.identity.fingerprint());
        let peers = self.peers()?;
        if peers.is_empty() {
            text.push_str("No hay equipos emparejados.");
        }
        let lines: Vec<_> = peers
            .iter()
            .map(|peer| {
                let permissions = match (peer.can_view_us, peer.we_can_view) {
                    (true, true) => "ve mi pantalla y yo la suya",
                    (true, false) => "ve mi pantalla",
                    (false, true) => "veo su pantalla",
                    (false, false) => "sin permisos",
                };
                // Con {:?} el nombre recibido no puede enviar códigos a la terminal.
                format!("{} | {:?} | {permissions}", peer.fingerprint, peer.name)
            })
            .collect();
        text.push_str(&lines.join("\n"));
        Ok(text)
    }

    /// Lee, cambia y guarda la lista sin que otro programa la cambie a la vez.
    fn change<T>(
        &self,
        edit: impl FnOnce(&mut Vec<Peer>) -> Result<T, SecurityError>,
    ) -> Result<T, SecurityError> {
        let _lock = lock(&self.dir)?;
        let mut peers = self.peers()?;
        let result = edit(&mut peers)?;
        let path = self.dir.join(PEERS_FILE);
        let json = known::to_json(&peers).ok_or_else(|| SecurityError::Damaged(path.clone()))?;
        write_private(&path, &json)?;
        Ok(result)
    }
}

/// Carpeta de datos de ShareDesktop para el usuario actual.
pub fn data_dir() -> Result<PathBuf, SecurityError> {
    let from_env = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(windows) {
        return from_env("LOCALAPPDATA")
            .map(|dir| dir.join("ShareDesktop"))
            .ok_or(SecurityError::NoDataDir);
    }
    from_env("XDG_DATA_HOME")
        .or_else(|| from_env("HOME").map(|home| home.join(".local/share")))
        .map(|dir| dir.join("sharedesktop"))
        .ok_or(SecurityError::NoDataDir)
}

/// Nombre con el que este equipo se presenta al emparejarse.
pub fn computer_name() -> String {
    const MAX_CHARS: usize = 60;
    env::var("COMPUTERNAME")
        .ok()
        .or_else(|| fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .map(|name| name.trim().chars().take(MAX_CHARS).collect::<String>())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "equipo sin nombre".into())
}

fn failed(path: &Path, error: io::Error) -> SecurityError {
    SecurityError::Io {
        path: path.into(),
        error,
    }
}

fn lock(dir: &Path) -> Result<File, SecurityError> {
    let path = dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| failed(&path, error))?;
    file.lock().map_err(|error| failed(&path, error))?;
    Ok(file)
}

/// Escribe en un archivo nuevo y luego reemplaza al anterior: un corte de luz no
/// deja medio archivo.
fn write_private(path: &Path, contents: &[u8]) -> Result<(), SecurityError> {
    let temporary = path.with_extension("tmp");
    let write = || {
        match fs::remove_file(&temporary) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    };
    write().map_err(|error| failed(path, error))
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// En Windows, la carpeta hereda los permisos del perfil del usuario.
#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(unix)]
fn check_private(path: &Path) -> Result<(), SecurityError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)
        .map_err(|error| failed(path, error))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        return Err(SecurityError::Exposed(path.into()));
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_private(_: &Path) -> Result<(), SecurityError> {
    Ok(())
}
