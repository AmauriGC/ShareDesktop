// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{fs, path::PathBuf};

use sharedesktop_security::{Capture, Permission, SecurityError, Store};

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn la_identidad_se_conserva_y_cada_equipo_tiene_la_suya() {
    let dir = folder("identidad");
    let first = Store::open(&dir).unwrap().identity().fingerprint();
    assert_eq!(Store::open(&dir).unwrap().identity().fingerprint(), first);
    let other = Store::open(folder("identidad-otra")).unwrap();
    assert_ne!(other.identity().fingerprint(), first);
}

#[test]
fn dos_programas_que_empiezan_a_la_vez_comparten_identidad() {
    let dir = folder("a-la-vez");
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let dir = dir.clone();
            std::thread::spawn(move || Store::open(dir).unwrap().identity().fingerprint())
        })
        .collect();
    let mut all: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    all.dedup();
    assert_eq!(all.len(), 1);
}

#[test]
fn una_clave_danada_o_perdida_no_se_reemplaza_en_silencio() {
    let dir = folder("danada");
    let peer = Store::open(folder("danada-otra")).unwrap();
    let store = Store::open(&dir).unwrap();
    store
        .add(
            peer.identity().fingerprint(),
            "otro",
            None,
            Permission::CanViewUs,
        )
        .unwrap();

    let key = dir.join("identidad.key");
    let saved = fs::read(&key).unwrap();
    fs::write(&key, b"no es una clave").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(matches!(Store::open(&dir), Err(SecurityError::Damaged(_))));
    fs::remove_file(&key).unwrap();
    assert!(matches!(
        Store::open(&dir),
        Err(SecurityError::MissingIdentity(_))
    ));
    assert!(!key.exists());
    fs::write(&key, saved).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    }

    let peers = dir.join("equipos.json");
    fs::write(&peers, b"{\"version\":1").unwrap();
    assert!(matches!(Store::open(&dir), Err(SecurityError::Damaged(_))));
    fs::write(&peers, b"{\"version\":2,\"otra\":[]}").unwrap();
    assert!(matches!(Store::open(&dir), Err(SecurityError::Newer(_))));
}

#[cfg(unix)]
#[test]
fn una_clave_que_otros_pueden_leer_no_se_usa() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder("permisos");
    Store::open(&dir).unwrap();
    let mode = |path: &PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let key = dir.join("identidad.key");
    assert_eq!((mode(&dir), mode(&key)), (0o700, 0o600));
    fs::set_permissions(&key, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(matches!(Store::open(&dir), Err(SecurityError::Exposed(_))));
}

#[test]
fn permisos_separados_y_olvidar() {
    let store = Store::open(folder("equipos")).unwrap();
    let peer = Store::open(folder("equipos-otro"))
        .unwrap()
        .identity()
        .fingerprint();
    use Permission::{CanViewUs, WeCanView};
    let can = |permission| store.find(peer, permission).unwrap().is_some();

    assert!(!can(CanViewUs) && !can(WeCanView));
    store.add(peer, "portátil", None, CanViewUs).unwrap();
    assert!(can(CanViewUs) && !can(WeCanView));
    store
        .add(
            peer,
            "portátil nuevo",
            Some("192.168.0.2:7420".into()),
            WeCanView,
        )
        .unwrap();
    assert!(can(CanViewUs) && can(WeCanView));
    let peers = store.peers().unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].name, "portátil nuevo");

    // La lista no enseña direcciones ni huellas completas.
    let text = store.describe_peers().unwrap();
    assert!(text.contains(&peer.to_string()));
    assert!(!text.contains("192.168"));

    for bad in ["", "1", "0000-0000-0000-0000", "zzzzzzzz"] {
        assert!(matches!(store.forget(bad), Err(SecurityError::NoSuchPeer)));
    }
    store.forget(&peer.to_string().to_uppercase()).unwrap();
    assert!(!can(CanViewUs) && !can(WeCanView));
}

/// Clave de ejemplo pública, del RFC 8032 (7.1, prueba 1). No es de ningún equipo.
const SEED: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
const PUBLIC_KEY: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

/// Cambiar de biblioteca criptográfica no debe obligar a emparejar de nuevo. Los
/// archivos tienen el formato que dejaba la primera versión, que usaba `ring`.
#[test]
fn una_identidad_y_unos_equipos_ya_guardados_siguen_sirviendo() {
    let bytes = |hex: &str| -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    };
    let dir = folder("guardados");
    let peer = Store::open(folder("guardados-otro")).unwrap();
    // Crea la carpeta con sus permisos y un equipo, y luego pone la clave antigua.
    let peer = peer.identity().fingerprint();
    Store::open(&dir)
        .unwrap()
        .add(peer, "otro", None, Permission::CanViewUs)
        .unwrap();
    let mut key = bytes("3051020101300506032b657004220420");
    key.extend(bytes(SEED));
    key.extend(bytes("812100"));
    key.extend(bytes(PUBLIC_KEY));
    assert_eq!(key.len(), 83);
    fs::write(dir.join("identidad.key"), &key).unwrap();

    let store = Store::open(&dir).unwrap();
    // SHA-256 de la clave pública, calculado aparte.
    assert_eq!(
        store.identity().fingerprint().to_string(),
        "06e3-fd8f-da29-bb60"
    );
    assert!(store.find(peer, Permission::CanViewUs).unwrap().is_some());
    assert_eq!(fs::read(dir.join("identidad.key")).unwrap(), key);
}

#[test]
fn el_permiso_de_captura_se_usa_una_sola_vez_y_se_puede_olvidar() {
    let dir = folder("permiso-de-captura");
    let store = Store::open(&dir).unwrap();
    assert!(
        store
            .take_capture_permission(Capture::Copy)
            .unwrap()
            .is_none()
    );
    store.forget_capture_permissions().unwrap();

    store.save_capture_permission(Capture::Copy, "uno").unwrap();
    store.save_capture_permission(Capture::Copy, "dos").unwrap();
    assert!(store.has_capture_permission(Capture::Copy));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("permiso-pantalla");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // Si otros pudieron leerlo, no se usa.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.take_capture_permission(Capture::Copy).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(
        store
            .take_capture_permission(Capture::Copy)
            .unwrap()
            .unwrap()
            .as_str(),
        "dos"
    );
    assert!(
        store
            .take_capture_permission(Capture::Copy)
            .unwrap()
            .is_none()
    );

    // Uno absurdo se descarta sin leerlo y no impide compartir.
    store
        .save_capture_permission(Capture::Copy, &"x".repeat(5000))
        .unwrap();
    assert!(
        store
            .take_capture_permission(Capture::Copy)
            .unwrap()
            .is_none()
    );
    assert!(!store.has_capture_permission(Capture::Copy));

    // Cada cosa tiene el suyo, y se olvidan juntos.
    store
        .save_capture_permission(Capture::Copy, "tres")
        .unwrap();
    assert!(!store.has_capture_permission(Capture::NewScreen));
    store
        .save_capture_permission(Capture::NewScreen, "cuatro")
        .unwrap();
    assert!(store.has_capture_permission(Capture::Copy));
    store.forget_capture_permissions().unwrap();
    assert!(!store.has_capture_permission(Capture::Copy));
    assert!(!store.has_capture_permission(Capture::NewScreen));
}
