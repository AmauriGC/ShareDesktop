//! Lo que la aplicación recuerda: configuración, temas y funciones en prueba.
//!
//! No sabe nada de ventanas, de video ni de la red. Nunca guarda claves ni códigos.

mod color;
mod error;
mod features;
mod file;
mod image;
mod read;
mod settings;
mod theme;

pub use color::{Color, contrast, is_distinguishable, readable_on};
pub use error::SettingsError;
pub use features::{FEATURES, Feature, Section, Stage, System, feature};
pub use file::{Loaded, SettingsFile, config_dir};
pub use image::{HZ_OPTIONS, ImageOverrides, ImageSettings, MBPS_RANGE, Quality, Resolution};
pub use settings::{Settings, VERSION};
pub use theme::{
    Background, Base, Font, Look, MAX_THEME_BYTES, MAX_TRANSPARENCY, Menu, Motion, Palette, Side,
    Spacing, Theme, Tone,
};
