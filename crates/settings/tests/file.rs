//! El archivo de configuración: lo que se conserva y lo que pasa cuando algo va mal.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use proptest::prelude::*;
use sharedesktop_settings::{
    Background, Base, Color, Font, ImageOverrides, Loaded, Menu, Motion, Quality, Resolution,
    Settings, SettingsError, SettingsFile, Side, Spacing, Theme,
};

const PEER: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("settings")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// Carpeta con ese archivo de configuración.
fn with(name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let dir = dir(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("configuracion.toml"), contents).unwrap();
    dir
}

fn open(dir: &Path) -> Loaded {
    SettingsFile::open(dir).unwrap()
}

fn contents(dir: &Path) -> String {
    fs::read_to_string(dir.join("configuracion.toml")).unwrap()
}

fn sample() -> Settings {
    let mut settings = Settings {
        fullscreen: true,
        theme: Theme {
            base: Base::Forest,
            accent: Some(Color([0xf2, 0xcd, 0x8c])),
            background: Some(Background::Landscape),
            background_color: None,
            tone: None,
            transparency: Some(20),
            blur: Some(8),
            font: Some(Font::Atkinson),
            size: Some(18),
            spacing: Some(Spacing::Wide),
            radius: Some(4),
            menu: Some(Menu::Hover),
            side: Some(Side::Right),
            motion: Some(Motion::Lively),
        },
        ..Settings::default()
    };
    settings.image.quality = Quality::Custom;
    settings.image.custom_mbps = 35;
    settings.image.hz = 30;
    settings.image.resolution = Resolution::Size(1280, 720);
    settings.features.insert("audio".into(), true);
    let changes = ImageOverrides {
        quality: Some(Quality::Fast),
        ..ImageOverrides::default()
    };
    settings.peers.insert(PEER.into(), changes);
    settings
}

#[test]
fn el_archivo_de_la_version_1_se_sigue_abriendo() {
    let dir = with("v1", include_str!("muestras/v1.toml"));
    let loaded = open(&dir);
    assert_eq!(loaded.settings, sample());
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    // Es más nueva que ese archivo: empieza activada.
    assert!(loaded.settings.gpu);
    // Los cambios de un equipo se suman a lo general.
    let image = loaded.settings.image_for(PEER);
    assert_eq!((image.mbps(), image.hz), (10, 30));
    assert_eq!(loaded.settings.image_for("otro").mbps(), 35);
    // El archivo la nombra, pero todavía no existe.
    assert!(!loaded.settings.is_on("audio"));
}

#[test]
fn guarda_y_vuelve_a_leer_lo_mismo() {
    let dir = dir("ida-y-vuelta");
    let mut loaded = open(&dir);
    assert_eq!(loaded.settings, Settings::default());
    assert!(!dir.exists(), "abrir no escribe nada");
    let changed = Settings {
        gpu: false,
        ..sample()
    };
    loaded.file.save(&changed).unwrap();
    assert_eq!(open(&dir).settings, changed);
    // Volver al inicio quita lo que ya no difiere de la base.
    loaded.file.save(&Settings::default()).unwrap();
    assert_eq!(open(&dir).settings, Settings::default());
    assert!(!contents(&dir).contains(PEER) && !contents(&dir).contains("principal"));
}

#[test]
fn conserva_las_claves_desconocidas() {
    let text = format!(
        "version = 1\nnuevo = 'a'\n[imagen]\nmbps = 30\nhdr = true\n[tema]\nbase = 'mono'\n\
         [tema.forma]\nsombra = 2\n[funciones]\nholograma = true\n[monitores]\nx = [1, 2]\n\
         [equipos.{PEER}]\napodo = 'sala'\n"
    );
    let dir = with("desconocidas", text);
    let mut loaded = open(&dir);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert!(!loaded.settings.is_on("holograma"));
    let mut settings = loaded.settings;
    settings.image.hz = 30;
    settings.theme = settings.theme.with_base(Base::Plum);
    loaded.file.save(&settings).unwrap();
    let saved: toml::Table = contents(&dir).parse().unwrap();
    assert_eq!(saved["nuevo"].as_str(), Some("a"));
    assert_eq!(saved["imagen"]["hdr"].as_bool(), Some(true));
    assert_eq!(saved["imagen"]["frecuencia"].as_integer(), Some(30));
    assert_eq!(saved["tema"]["base"].as_str(), Some("ciruela"));
    assert_eq!(saved["tema"]["forma"]["sombra"].as_integer(), Some(2));
    assert_eq!(saved["funciones"]["holograma"].as_bool(), Some(true));
    assert_eq!(saved["monitores"]["x"][1].as_integer(), Some(2));
    assert_eq!(saved["equipos"][PEER]["apodo"].as_str(), Some("sala"));
}

#[test]
fn un_archivo_danado_se_aparta() {
    let samples: [&[u8]; 6] = [
        b"version = 1\n[imagen\nmbps",
        b"",
        b"[imagen]\nmbps = 20\n",
        b"version = 'uno'",
        b"version = 0",
        &[0xff, 0xfe, 0, 1, 2],
    ];
    for (index, sample) in samples.into_iter().enumerate() {
        let dir = with(&format!("danado-{index}"), sample);
        let mut loaded = open(&dir);
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(loaded.warnings.len(), 1);
        let kept = fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
        assert!(kept.file_name().to_string_lossy().contains("danada"));
        assert_eq!(fs::read(kept.path()).unwrap(), sample);
        // Y se puede seguir guardando.
        loaded.file.save(&Settings::default()).unwrap();
        assert!(open(&dir).warnings.is_empty());
    }
}

#[test]
fn un_valor_absurdo_no_afecta_a_los_demas() {
    let text = "version = 1\n[imagen]\nmbps = 9999\nfrecuencia = 30\ncalidad = 'personalizada'\n\
                [tema]\nbase = 'noche'\ntexto = 5\n[ventana]\npantalla_completa = 'si'\n";
    let loaded = open(&with("absurdo", text));
    assert_eq!(loaded.settings.image.hz, 30);
    assert_eq!(loaded.settings.image.mbps(), 20);
    assert_eq!(loaded.settings.theme.base, Base::Night);
    assert_eq!(loaded.warnings.len(), 3, "{:?}", loaded.warnings);
}

#[test]
fn una_version_mas_nueva_se_usa_pero_no_se_sobrescribe() {
    let text = "version = 7\n[imagen]\nfrecuencia = 30\ncalidad = 'cinematografica'\n";
    let dir = with("mas-nueva", text);
    let mut loaded = open(&dir);
    assert_eq!(loaded.settings.image.hz, 30);
    assert!(loaded.warnings[0].contains("más nueva"));
    let result = loaded.file.save(&loaded.settings);
    assert!(matches!(result, Err(SettingsError::Newer(_))));
    assert_eq!(contents(&dir), text);
}

#[test]
fn un_corte_al_escribir_no_dana_lo_guardado() {
    let dir = dir("corte");
    let mut loaded = open(&dir);
    loaded.file.save(&sample()).unwrap();
    // Así queda la carpeta si el equipo se apaga a mitad de la siguiente escritura.
    fs::write(dir.join("configuracion.tmp"), "version = 1\n[ima").unwrap();
    let mut loaded = open(&dir);
    assert_eq!(loaded.settings, sample());
    loaded.file.save(&Settings::default()).unwrap();
    assert_eq!(open(&dir).settings, Settings::default());
    assert!(!dir.join("configuracion.tmp").exists());

    // Si no se puede escribir, el anterior sigue entero y hay un error.
    fs::create_dir(dir.join("configuracion.tmp")).unwrap();
    assert!(loaded.file.save(&sample()).is_err());
    assert_eq!(open(&dir).settings, Settings::default());
}

proptest! {
    #[test]
    fn un_tema_cualquiera_no_hace_fallar(text in "\\PC{0,200}") {
        let _ = Theme::import(&text);
        let _ = Theme::import(&format!("version = 1\nbase = 'mono'\n{text}"));
    }
}
