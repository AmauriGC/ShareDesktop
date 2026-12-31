use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum System {
    Windows,
    Linux,
}

impl System {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "estado", rename_all = "lowercase")]
pub enum Stage {
    Normal,
    /// Funciona, pero empieza apagada.
    #[serde(rename = "en_prueba")]
    Testing,
    /// Todavía no existe. Se muestra desactivada, con el motivo.
    #[serde(rename = "pendiente")]
    Pending {
        motivo: &'static str,
    },
}

/// Dónde se muestra una función.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    #[serde(rename = "inicio")]
    Home,
    #[serde(rename = "pantallas")]
    Screens,
    #[serde(rename = "imagen")]
    Image,
    #[serde(rename = "ajustes")]
    Settings,
    /// Funciones en prueba, dentro de Ajustes.
    #[serde(rename = "pruebas")]
    Labs,
}

/// Una función de la aplicación. Cada una se puede apagar sin afectar a las demás.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Feature {
    pub id: &'static str,
    #[serde(rename = "nombre")]
    pub name: &'static str,
    #[serde(rename = "nota")]
    pub note: &'static str,
    #[serde(flatten)]
    pub stage: Stage,
    #[serde(rename = "sistemas")]
    pub systems: &'static [System],
    #[serde(rename = "seccion")]
    pub section: Section,
}

const ALL: &[System] = &[System::Windows, System::Linux];

const fn normal(
    id: &'static str,
    name: &'static str,
    note: &'static str,
    systems: &'static [System],
) -> Feature {
    Feature {
        id,
        name,
        note,
        stage: Stage::Normal,
        systems,
        section: Section::Home,
    }
}

const fn pending(
    section: Section,
    id: &'static str,
    name: &'static str,
    note: &'static str,
    motivo: &'static str,
) -> Feature {
    Feature {
        id,
        name,
        note,
        stage: Stage::Pending { motivo },
        systems: ALL,
        section,
    }
}

const LATER: &str = "Todavía no está hecho";

/// Único lugar donde se registran. Una función nueva se añade aquí, como `Testing`.
pub const FEATURES: &[Feature] = &[
    normal(
        "compartir",
        "Compartir mi escritorio",
        "Otro equipo muestra una pantalla de este",
        &[System::Windows],
    ),
    normal(
        "ver",
        "Usar como pantalla",
        "Muestra el escritorio de otro equipo",
        ALL,
    ),
    pending(
        Section::Screens,
        "acomodo",
        "Acomodar las pantallas",
        "Coloca cada pantalla en su lugar real",
        "Necesita el monitor virtual, que llegará en otra versión",
    ),
    pending(
        Section::Settings,
        "inicio",
        "Abrir al iniciar el equipo",
        "Se queda en la bandeja del sistema",
        LATER,
    ),
    pending(
        Section::Settings,
        "bandeja",
        "Seguir en la bandeja al cerrar",
        "La conexión no se corta",
        LATER,
    ),
    pending(
        Section::Settings,
        "reconectar",
        "Reconectar equipos conocidos",
        "Cuando vuelvan a la red",
        LATER,
    ),
    pending(
        Section::Settings,
        "bateria",
        "Ahorrar con batería",
        "Baja a 30 Hz",
        LATER,
    ),
    pending(
        Section::Image,
        "adaptar",
        "Bajar la calidad si la red empeora",
        "Se ajusta sola",
        LATER,
    ),
    pending(
        Section::Labs,
        "toque",
        "Tocar desde el teléfono",
        "Controla el escritorio con el dedo",
        LATER,
    ),
    pending(
        Section::Labs,
        "portapapeles",
        "Portapapeles compartido",
        "Copia en un equipo y pega en otro",
        LATER,
    ),
    pending(
        Section::Labs,
        "audio",
        "Audio",
        "Escucha el sonido en la otra pantalla",
        LATER,
    ),
    pending(
        Section::Labs,
        "gpu",
        "Comprimir con la GPU",
        "Libera al procesador",
        "Ya funciona por separado y llegará en la próxima versión",
    ),
];

pub fn feature(id: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|feature| feature.id == id)
}

impl Feature {
    pub fn exists_on(&self, system: System) -> bool {
        !matches!(self.stage, Stage::Pending { .. }) && self.systems.contains(&system)
    }

    /// `chosen` es lo que guardó el usuario; solo cuenta en las que están en prueba.
    pub fn is_on(&self, chosen: Option<bool>, system: System) -> bool {
        self.exists_on(system)
            && match self.stage {
                Stage::Normal => true,
                Stage::Testing => chosen.unwrap_or(false),
                Stage::Pending { .. } => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identificadores_unicos_y_con_sistema() {
        for (index, feature) in FEATURES.iter().enumerate() {
            assert!(!feature.systems.is_empty(), "{}", feature.id);
            assert!(
                FEATURES[index + 1..]
                    .iter()
                    .all(|other| other.id != feature.id)
            );
        }
        assert!(feature("ver").is_some() && feature("otra").is_none());
    }

    #[test]
    fn lo_que_esta_en_prueba_empieza_apagado() {
        let testing = Feature {
            stage: Stage::Testing,
            systems: &[System::Linux],
            ..FEATURES[0]
        };
        assert!(!testing.is_on(None, System::Linux));
        assert!(testing.is_on(Some(true), System::Linux));
        assert!(!testing.is_on(Some(true), System::Windows));
        // Lo que no existe no se enciende aunque el archivo lo diga.
        let audio = feature("audio").unwrap();
        assert!(!audio.is_on(Some(true), System::Windows));
        // Lo normal no se apaga desde aquí.
        assert!(feature("ver").unwrap().is_on(Some(false), System::Linux));
        assert!(!feature("compartir").unwrap().is_on(None, System::Linux));
    }
}
