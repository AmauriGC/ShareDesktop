use std::{fmt, ops::RangeInclusive, str::FromStr};

use serde::Serialize;
use toml::Table;

use crate::read::{Reader, put};

pub const MBPS_RANGE: RangeInclusive<u32> = 5..=60;
/// Más de 60 Hz llegará cuando esté medido y el receptor lo admita.
pub const HZ_OPTIONS: [u32; 2] = [30, 60];

/// Mbps de cada calidad. Con `Custom` los elige el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Quality {
    #[serde(rename = "rapida")]
    Fast,
    #[default]
    #[serde(rename = "equilibrada")]
    Balanced,
    #[serde(rename = "nitida")]
    Sharp,
    #[serde(rename = "personalizada")]
    Custom,
}

impl Quality {
    pub const ALL: [Self; 4] = [Self::Fast, Self::Balanced, Self::Sharp, Self::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Self::Fast => "rapida",
            Self::Balanced => "equilibrada",
            Self::Sharp => "nitida",
            Self::Custom => "personalizada",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|quality| quality.id() == id)
    }

    /// `None` si los elige el usuario.
    pub fn mbps(self) -> Option<u32> {
        match self {
            Self::Fast => Some(10),
            Self::Balanced => Some(20),
            Self::Sharp => Some(40),
            Self::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Resolution {
    /// La de la pantalla que se comparte.
    #[default]
    Auto,
    Size(u32, u32),
}

impl Resolution {
    pub const OPTIONS: [Self; 4] = [
        Self::Auto,
        Self::Size(1920, 1080),
        Self::Size(1600, 900),
        Self::Size(1280, 720),
    ];
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => write!(f, "auto"),
            Self::Size(width, height) => write!(f, "{width}x{height}"),
        }
    }
}

impl FromStr for Resolution {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        Self::OPTIONS
            .into_iter()
            .find(|option| option.to_string() == text)
            .ok_or(())
    }
}

impl Serialize for Resolution {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Cómo se envía la imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ImageSettings {
    pub quality: Quality,
    /// Solo cuentan con la calidad personalizada.
    pub custom_mbps: u32,
    pub hz: u32,
    pub resolution: Resolution,
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            quality: Quality::default(),
            custom_mbps: 20,
            hz: 60,
            resolution: Resolution::default(),
        }
    }
}

impl ImageSettings {
    pub fn mbps(&self) -> u32 {
        self.quality.mbps().unwrap_or(self.custom_mbps)
    }

    /// Aplica los cambios propios de un equipo.
    pub fn with(self, changes: &ImageOverrides) -> Self {
        Self {
            quality: changes.quality.unwrap_or(self.quality),
            custom_mbps: changes.custom_mbps.unwrap_or(self.custom_mbps),
            hz: changes.hz.unwrap_or(self.hz),
            resolution: changes.resolution.unwrap_or(self.resolution),
        }
    }
}

/// Lo que un equipo conocido tiene distinto de lo general.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct ImageOverrides {
    pub quality: Option<Quality>,
    pub custom_mbps: Option<u32>,
    pub hz: Option<u32>,
    pub resolution: Option<Resolution>,
}

impl ImageOverrides {
    pub(crate) fn read(mut from: Reader<'_>) -> Self {
        Self {
            quality: from.text("calidad", Quality::parse),
            custom_mbps: from.number("mbps", |mbps| MBPS_RANGE.contains(&mbps)),
            hz: from.number("frecuencia", |hz| HZ_OPTIONS.contains(&hz)),
            resolution: from.text("resolucion", |text| text.parse().ok()),
        }
    }

    pub(crate) fn write(&self, table: &mut Table) {
        put(table, "calidad", self.quality.map(Quality::id));
        put(table, "mbps", self.custom_mbps);
        put(table, "frecuencia", self.hz);
        let resolution = self.resolution.map(|resolution| resolution.to_string());
        put(table, "resolucion", resolution);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl From<ImageSettings> for ImageOverrides {
    fn from(image: ImageSettings) -> Self {
        Self {
            quality: Some(image.quality),
            custom_mbps: Some(image.custom_mbps),
            hz: Some(image.hz),
            resolution: Some(image.resolution),
        }
    }
}
