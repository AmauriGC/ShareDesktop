use std::collections::BTreeMap;

use toml::Table;

use crate::{
    FEATURES, ImageOverrides, ImageSettings, System, Theme, feature,
    read::{Reader, put, update},
};

/// Versión del archivo que escribe este programa.
pub const VERSION: u32 = 1;
/// Letras de una huella completa.
const FINGERPRINT_CHARS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub image: ImageSettings,
    /// Comprime con la GPU si funciona. Apagada, siempre con el procesador.
    pub gpu: bool,
    /// No volver a preguntar qué pantalla se comparte, donde lo pregunta el sistema.
    pub remember_permission: bool,
    /// El video ocupa toda la pantalla al conectar.
    pub fullscreen: bool,
    pub theme: Theme,
    /// Lo que el usuario encendió o apagó de las funciones en prueba.
    pub features: BTreeMap<String, bool>,
    /// Cambios propios de cada equipo, por su huella.
    pub peers: BTreeMap<String, ImageOverrides>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            image: ImageSettings::default(),
            gpu: true,
            remember_permission: false,
            fullscreen: false,
            theme: Theme::default(),
            features: BTreeMap::new(),
            peers: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Imagen que toca para un equipo: la general con sus cambios.
    pub fn image_for(&self, fingerprint: &str) -> ImageSettings {
        match self.peers.get(fingerprint) {
            Some(changes) => self.image.with(changes),
            None => self.image,
        }
    }

    pub fn is_on(&self, id: &str) -> bool {
        let chosen = self.features.get(id).copied();
        feature(id).is_some_and(|feature| feature.is_on(chosen, System::current()))
    }

    pub(crate) fn read(table: &Table, problems: &mut Vec<String>) -> Self {
        let mut from = Reader::new(table, problems);
        let mut section = from.section("imagen");
        let gpu = section.flag("gpu").unwrap_or(true);
        let image = ImageSettings::default().with(&ImageOverrides::read(section));
        let remember_permission = from
            .section("compartir")
            .flag("recordar_permiso")
            .unwrap_or(false);
        let fullscreen = from
            .section("ventana")
            .flag("pantalla_completa")
            .unwrap_or(false);
        let theme = Theme::read(&mut from.section("tema"));
        let mut section = from.section("funciones");
        let mut features = BTreeMap::new();
        for id in section.names() {
            // Las que no se conocen siguen en el archivo, pero aquí no cuentan.
            if feature(&id).is_some()
                && let Some(on) = section.flag(&id)
            {
                features.insert(id, on);
            }
        }
        let mut section = from.section("equipos");
        let mut peers = BTreeMap::new();
        for fingerprint in section.names() {
            if is_fingerprint(&fingerprint) {
                let changes = ImageOverrides::read(section.section(&fingerprint));
                peers.insert(fingerprint, changes);
            }
        }
        Self {
            image,
            gpu,
            remember_permission,
            fullscreen,
            theme,
            features,
            peers,
        }
    }

    /// Escribe sobre lo que ya había, para conservar las claves desconocidas.
    pub(crate) fn write(&self, table: &mut Table) {
        put(table, "version", Some(VERSION));
        update(table, "imagen", |table| {
            ImageOverrides::from(self.image).write(table);
            put(table, "gpu", Some(self.gpu));
        });
        update(table, "compartir", |table| {
            put(table, "recordar_permiso", Some(self.remember_permission));
        });
        update(table, "ventana", |table| {
            put(table, "pantalla_completa", Some(self.fullscreen));
        });
        update(table, "tema", |table| self.theme.write(table));
        update(table, "funciones", |table| {
            for feature in FEATURES {
                put(table, feature.id, self.features.get(feature.id).copied());
            }
        });
        update(table, "equipos", |table| {
            // Un equipo sin cambios se borra; el que no se entiende se deja.
            let known: Vec<_> = table
                .keys()
                .filter(|key| is_fingerprint(key))
                .cloned()
                .collect();
            for fingerprint in known.iter().chain(self.peers.keys()) {
                let changes = self.peers.get(fingerprint).copied().unwrap_or_default();
                update(table, fingerprint, |table| changes.write(table));
            }
        });
    }
}

fn is_fingerprint(text: &str) -> bool {
    text.len() == FINGERPRINT_CHARS && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
