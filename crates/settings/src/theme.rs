use serde::Serialize;
use toml::{Table, Value};

use crate::{
    Color, SettingsError, is_distinguishable,
    read::{Reader, put, update},
    readable_on,
};

/// Un tema es texto corto. Más que esto no es un tema.
pub const MAX_THEME_BYTES: usize = 16 * 1024;
const THEME_VERSION: u32 = 1;
/// La mayor que se puede pedir. Al dibujar se baja si el texto deja de leerse.
pub const MAX_TRANSPARENCY: u32 = 70;
/// La que se pone al elegir un fondo con dibujo, para que se vea.
const PICTURE_TRANSPARENCY: u32 = 45;
const MAX_BLUR: u32 = 30;
const MAX_RADIUS: u32 = 22;
const MIN_SIZE: u32 = 14;
const MAX_SIZE: u32 = 22;

/// Lista cerrada de valores, cada uno con su nombre en el archivo.
macro_rules! choices {
    ($(#[$meta:meta])* $name:ident { $($(#[$inner:meta])* $value:ident = $id:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
        pub enum $name {
            $($(#[$inner])* #[serde(rename = $id)] $value),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$value),+];

            pub fn id(self) -> &'static str {
                match self {
                    $(Self::$value => $id),+
                }
            }

            pub fn parse(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.id() == id)
            }
        }
    };
}

choices!(
    /// Temas incluidos. Los del usuario parten de uno de ellos.
    Base {
        #[default]
        Mono = "mono",
        Night = "noche",
        Graphite = "grafito",
        Light = "claro",
        Forest = "bosque",
        Plum = "ciruela",
        Contrast = "contraste",
    }
);
choices!(Background {
    #[default]
    Color = "color",
    Landscape = "paisaje",
    Photo = "foto",
});
choices!(
    /// De dónde salen los colores de los paneles cuando el fondo es una imagen.
    Tone {
        #[default]
        Picture = "imagen",
        Theme = "tema",
    }
);
choices!(Font {
    #[default]
    Figtree = "Figtree",
    Atkinson = "Atkinson Hyperlegible",
    SpaceGrotesk = "Space Grotesk",
    JetBrainsMono = "JetBrains Mono",
    System = "system-ui",
});
choices!(Spacing {
    Compact = "compacto",
    #[default]
    Normal = "normal",
    Wide = "amplio",
});
choices!(Menu {
    #[default]
    Open = "abierto",
    Compact = "compacto",
    Hover = "al pasar",
});
choices!(Side {
    #[default]
    Left = "izquierda",
    Right = "derecha",
});
choices!(Motion {
    None = "ninguna",
    #[default]
    Soft = "suaves",
    Lively = "vivas",
});

impl Spacing {
    pub fn pixels(self) -> u32 {
        match self {
            Self::Compact => 10,
            Self::Normal => 16,
            Self::Wide => 22,
        }
    }

    /// En el archivo va en píxeles, como en el prototipo.
    fn from_pixels(pixels: u32) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|spacing| spacing.pixels() == pixels)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Palette {
    pub label: &'static str,
    pub background: Color,
    pub surface: Color,
    pub field: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub second: Color,
}

impl Base {
    pub fn palette(self) -> Palette {
        let (label, colors) = match self {
            Self::Mono => (
                "Mono",
                [
                    0xe6e6e8, 0xffffff, 0xf4f4f5, 0x111112, 0x55555a, 0xd2d2d6, 0x111112, 0x8c8c92,
                ],
            ),
            Self::Night => (
                "Mono noche",
                [
                    0x0b0b0c, 0x19191b, 0x232326, 0xf5f5f5, 0xb8b8bd, 0x434348, 0xffffff, 0x98989e,
                ],
            ),
            Self::Graphite => (
                "Grafito",
                [
                    0x121316, 0x232529, 0x2d3035, 0xf5f4f0, 0xbfc0c4, 0x4a4e55, 0xff8a5c, 0x8dbcff,
                ],
            ),
            Self::Light => (
                "Claro",
                [
                    0xd9dee6, 0xffffff, 0xf3f5f8, 0x181b20, 0x4d535c, 0xc3c9d2, 0xc23d17, 0x1f55c0,
                ],
            ),
            Self::Forest => (
                "Bosque",
                [
                    0x0b1d17, 0x17332a, 0x1f4035, 0xeef7f0, 0xb5cfc2, 0x3f6556, 0xa5e3b4, 0xf2cd8c,
                ],
            ),
            Self::Plum => (
                "Ciruela",
                [
                    0x22101e, 0x3a2034, 0x492a42, 0xfdf1f8, 0xdcbdd1, 0x73506a, 0xff9fd0, 0xa4caff,
                ],
            ),
            Self::Contrast => (
                "Contraste",
                [
                    0x000000, 0x000000, 0x000000, 0xffffff, 0xffffff, 0xffffff, 0xffe100, 0x00e5ff,
                ],
            ),
        };
        let [background, surface, field, ink, muted, line, accent, second] =
            colors.map(|value: u32| {
                let [_, r, g, b] = value.to_be_bytes();
                Color([r, g, b])
            });
        Palette {
            label,
            background,
            surface,
            field,
            ink,
            muted,
            line,
            accent,
            second,
        }
    }
}

/// Un tema del usuario: su base y solo lo que cambia. Lo que falta se toma de la base,
/// así que una opción nueva no rompe un tema antiguo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Theme {
    pub base: Base,
    pub accent: Option<Color>,
    pub background: Option<Background>,
    pub background_color: Option<Color>,
    pub tone: Option<Tone>,
    pub transparency: Option<u32>,
    pub blur: Option<u32>,
    pub font: Option<Font>,
    pub size: Option<u32>,
    pub spacing: Option<Spacing>,
    pub radius: Option<u32>,
    pub menu: Option<Menu>,
    pub side: Option<Side>,
    pub motion: Option<Motion>,
}

/// Un tema ya completo, listo para dibujar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Look {
    pub base: Base,
    pub colors: Palette,
    /// Texto sobre el color principal y sobre el secundario.
    pub on_accent: Color,
    pub on_second: Color,
    pub accent_is_distinguishable: bool,
    pub accent_contrast: f64,
    pub background: Background,
    #[serde(rename = "tono")]
    pub tone: Tone,
    pub transparency: u32,
    pub blur: u32,
    pub font: Font,
    pub size: u32,
    pub spacing: Spacing,
    pub space: u32,
    pub radius: u32,
    pub menu: Menu,
    pub side: Side,
    pub motion: Motion,
}

impl Theme {
    pub fn look(&self) -> Look {
        let mut colors = self.base.palette();
        let background = self.background.unwrap_or_default();
        colors.accent = self.accent.unwrap_or(colors.accent);
        if background == Background::Color {
            colors.background = self.background_color.unwrap_or(colors.background);
        }
        let transparency = self.transparency.unwrap_or(match background {
            Background::Color => 0,
            Background::Landscape | Background::Photo => PICTURE_TRANSPARENCY,
        });
        let spacing = self.spacing.unwrap_or_default();
        Look {
            base: self.base,
            colors,
            on_accent: readable_on(colors.accent),
            on_second: readable_on(colors.second),
            accent_is_distinguishable: is_distinguishable(colors.accent, colors.surface),
            accent_contrast: crate::contrast(colors.accent, colors.surface),
            background,
            tone: self.tone.unwrap_or_default(),
            transparency,
            blur: self.blur.unwrap_or(14),
            font: self.font.unwrap_or_default(),
            size: self.size.unwrap_or(16),
            spacing,
            space: spacing.pixels(),
            radius: self.radius.unwrap_or(10),
            menu: self.menu.unwrap_or_default(),
            side: self.side.unwrap_or_default(),
            motion: self.motion.unwrap_or_default(),
        }
    }

    /// Cambia de tema base y vuelve a sus colores. Lo demás se conserva.
    pub fn with_base(self, base: Base) -> Self {
        Self {
            base,
            accent: None,
            background_color: None,
            ..self
        }
    }

    /// Cambia una opción por su nombre en el archivo, por ejemplo `texto.tamano`.
    /// Sin valor, vuelve a la de la base.
    pub fn set(&mut self, key: &str, value: Option<Value>) -> Result<(), SettingsError> {
        let unknown = || SettingsError::Theme(format!("no existe la opción {key}"));
        let mut table = Table::new();
        self.write(&mut table);
        let (section, name) = key.split_once('.').unwrap_or(("", key));
        let known = match section {
            "" => name == "base",
            _ => KEYS.contains(&key),
        };
        if !known {
            return Err(unknown());
        }
        if section.is_empty() {
            put(&mut table, name, value);
        } else {
            update(&mut table, section, |table| put(table, name, value));
        }
        *self = Self::strict(&table)?;
        Ok(())
    }

    /// Texto para guardar en un archivo o compartir. Solo lleva datos: ni rutas ni
    /// direcciones. La imagen de fondo no se incluye.
    pub fn export(&self) -> Result<String, SettingsError> {
        let mut table = Table::new();
        table.insert("version".into(), i64::from(THEME_VERSION).into());
        self.write(&mut table);
        toml::to_string(&table).map_err(|error| SettingsError::Format(error.to_string()))
    }

    /// Lee un tema de otra persona. Rechaza cualquier valor que no sea válido.
    pub fn import(text: &str) -> Result<Self, SettingsError> {
        let invalid = |reason: &str| SettingsError::Theme(reason.into());
        if text.len() > MAX_THEME_BYTES {
            return Err(invalid("es demasiado grande"));
        }
        let table: Table = text
            .parse()
            .map_err(|_| invalid("no tiene el formato de un tema"))?;
        match table.get("version").and_then(Value::as_integer) {
            Some(version) if version == i64::from(THEME_VERSION) => {}
            Some(version) if version > i64::from(THEME_VERSION) => {
                return Err(invalid("es de una versión más nueva de ShareDesktop"));
            }
            _ => return Err(invalid("le falta la versión")),
        }
        if !table.contains_key("base") {
            return Err(invalid("no dice en qué tema se basa"));
        }
        Self::strict(&table)
    }

    fn strict(table: &Table) -> Result<Self, SettingsError> {
        let mut problems = Vec::new();
        let theme = Self::read(&mut Reader::new(table, &mut problems));
        match problems.into_iter().next() {
            Some(problem) => Err(SettingsError::Theme(problem)),
            None => Ok(theme),
        }
    }

    pub(crate) fn read(from: &mut Reader<'_>) -> Self {
        let color = |text: &str| text.parse().ok();
        let base = from.text("base", Base::parse).unwrap_or_default();
        let accent = from.section("color").text("principal", color);
        let mut section = from.section("fondo");
        let background = section.text("tipo", Background::parse);
        let background_color = section.text("color", color);
        let tone = section.text("tono", Tone::parse);
        let transparency = section.number("transparencia", |value| value <= MAX_TRANSPARENCY);
        let blur = section.number("desenfoque", |value| value <= MAX_BLUR);
        let mut section = from.section("texto");
        let font = section.text("letra", Font::parse);
        let size = section.number("tamano", |value| (MIN_SIZE..=MAX_SIZE).contains(&value));
        let mut section = from.section("forma");
        let spacing = section
            .number("espaciado", |value| Spacing::from_pixels(value).is_some())
            .and_then(Spacing::from_pixels);
        let radius = section.number("esquinas", |value| value <= MAX_RADIUS);
        let menu = section.text("menu", Menu::parse);
        let side = section.text("lado", Side::parse);
        let motion = from
            .section("movimiento")
            .text("animaciones", Motion::parse);
        Self {
            base,
            accent,
            background,
            background_color,
            tone,
            transparency,
            blur,
            font,
            size,
            spacing,
            radius,
            menu,
            side,
            motion,
        }
    }

    /// Conserva en `table` lo que no se conoce.
    pub(crate) fn write(&self, table: &mut Table) {
        let color = |color: Option<Color>| color.map(|color| color.to_string());
        table.insert("base".into(), self.base.id().into());
        update(table, "color", |table| {
            put(table, "principal", color(self.accent))
        });
        update(table, "fondo", |table| {
            put(table, "tipo", self.background.map(Background::id));
            put(table, "color", color(self.background_color));
            put(table, "tono", self.tone.map(Tone::id));
            put(table, "transparencia", self.transparency);
            put(table, "desenfoque", self.blur);
        });
        update(table, "texto", |table| {
            put(table, "letra", self.font.map(Font::id));
            put(table, "tamano", self.size);
        });
        update(table, "forma", |table| {
            put(table, "espaciado", self.spacing.map(Spacing::pixels));
            put(table, "esquinas", self.radius);
            put(table, "menu", self.menu.map(Menu::id));
            put(table, "lado", self.side.map(Side::id));
        });
        update(table, "movimiento", |table| {
            put(table, "animaciones", self.motion.map(Motion::id));
        });
    }
}

const KEYS: &[&str] = &[
    "color.principal",
    "fondo.tipo",
    "fondo.color",
    "fondo.tono",
    "fondo.transparencia",
    "fondo.desenfoque",
    "texto.letra",
    "texto.tamano",
    "forma.espaciado",
    "forma.esquinas",
    "forma.menu",
    "forma.lado",
    "movimiento.animaciones",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contrast;

    #[test]
    fn el_inicial_es_mono_y_todos_se_leen() {
        let look = Theme::default().look();
        assert_eq!(look.base, Base::Mono);
        assert_eq!(
            (look.size, look.space, look.radius, look.blur),
            (16, 16, 10, 14)
        );
        assert_eq!(Base::ALL.len(), 7);
        for &base in Base::ALL {
            let colors = base.palette();
            for text in [colors.ink, colors.muted] {
                for behind in [colors.surface, colors.field] {
                    assert!(contrast(text, behind) >= 4.5, "{base:?}");
                }
            }
            let look = Theme::default().with_base(base).look();
            assert!(look.accent_is_distinguishable, "{base:?}");
        }
    }

    #[test]
    fn solo_guarda_las_diferencias() {
        let mut theme = Theme::default();
        assert_eq!(theme.export().unwrap(), "version = 1\nbase = \"mono\"\n");
        theme.set("texto.tamano", Some(20.into())).unwrap();
        theme
            .set("color.principal", Some("#c23d17".into()))
            .unwrap();
        let text = theme.export().unwrap();
        assert!(!text.contains("letra") && !text.contains("fondo"), "{text}");
        assert_eq!(Theme::import(&text).unwrap(), theme);
        // Quitar la única opción de una sección quita la sección.
        theme.set("texto.tamano", None).unwrap();
        assert!(!theme.export().unwrap().contains("texto"));
        assert_eq!(theme.look().size, 16);
    }

    #[test]
    fn a_un_tema_antiguo_le_falta_lo_nuevo_y_usa_la_base() {
        // Un tema escrito cuando solo existía el color principal.
        let old = Theme::import("version = 1\nbase = 'bosque'\n[color]\nprincipal = '#ffffff'");
        let look = old.unwrap().look();
        assert_eq!(look.colors.accent, Color([255; 3]));
        assert_eq!(look.colors.surface, Base::Forest.palette().surface);
        assert_eq!(
            (look.size, look.font, look.motion),
            (16, Font::Figtree, Motion::Soft)
        );
        // Uno con imagen, de cuando los paneles eran siempre los del tema.
        let old = Theme::import("version = 1\nbase = 'claro'\n[fondo]\ntipo = 'foto'").unwrap();
        assert_eq!((old.tone, old.look().tone), (None, Tone::Picture));
        // Y uno con una opción que aquí no existe se abre igual.
        let newer = "version = 1\nbase = 'mono'\n[forma]\nsombra = 3\nesquinas = 4\n[otra]\nx = 1";
        assert_eq!(Theme::import(newer).unwrap().radius, Some(4));
    }

    #[test]
    fn cambiar_de_base_conserva_la_forma_pero_no_los_colores() {
        let mut theme = Theme::default();
        theme
            .set("color.principal", Some("#c23d17".into()))
            .unwrap();
        theme.set("forma.esquinas", Some(0.into())).unwrap();
        let theme = theme.with_base(Base::Plum);
        assert_eq!(theme.look().colors, Base::Plum.palette());
        assert_eq!(theme.look().radius, 0);
    }

    #[test]
    fn el_fondo_con_dibujo_se_ve_y_el_color_no_lo_tapa() {
        let mut theme = Theme::default();
        theme.set("fondo.tipo", Some("paisaje".into())).unwrap();
        theme.set("fondo.color", Some("#ff0000".into())).unwrap();
        let look = theme.look();
        assert_eq!(look.transparency, 45);
        assert_eq!(look.colors.background, Base::Mono.palette().background);
    }

    #[test]
    fn el_tono_se_exporta_y_vuelve_igual() {
        let mut theme = Theme::default();
        theme.set("fondo.tono", Some("tema".into())).unwrap();
        assert!(theme.set("fondo.tono", Some("otro".into())).is_err());
        let text = theme.export().unwrap();
        assert!(text.contains("tono = \"tema\""), "{text}");
        let read = Theme::import(&text).unwrap();
        assert_eq!((read, read.look().tone), (theme, Tone::Theme));
        theme.set("fondo.tono", None).unwrap();
        assert_eq!(theme, Theme::default());
    }

    #[test]
    fn los_absurdos_se_rechazan() {
        let huge = format!(
            "version = 1\nbase = 'mono'\n# {}",
            "x".repeat(MAX_THEME_BYTES)
        );
        for bad in [
            "",
            "no es un tema",
            "base = 'mono'",
            "version = 1",
            "version = 0\nbase = 'mono'",
            "version = 2\nbase = 'mono'",
            "version = 1\nbase = 'otro'",
            "version = 1\nbase = 7",
            "version = 1\nbase = 'mono'\ncolor = 3",
            "version = 1\nbase = 'mono'\n[color]\nprincipal = 'red; background: url(http://x)'",
            "version = 1\nbase = 'mono'\n[fondo]\ntipo = 'C:\\foto.png'",
            "version = 1\nbase = 'mono'\n[fondo]\ntono = '<b>x</b>'",
            "version = 1\nbase = 'mono'\n[fondo]\ntono = true",
            "version = 1\nbase = 'mono'\n[fondo]\ntransparencia = 75",
            "version = 1\nbase = 'mono'\n[fondo]\ntransparencia = 100",
            "version = 1\nbase = 'mono'\n[texto]\nletra = '<b>x</b>'",
            "version = 1\nbase = 'mono'\n[texto]\ntamano = -5",
            "version = 1\nbase = 'mono'\n[texto]\ntamano = 99999999999",
            "version = 1\nbase = 'mono'\n[texto]\ntamano = 16.5",
            "version = 1\nbase = 'mono'\n[forma]\nespaciado = 17",
            "version = 1\nbase = 'mono'\n[movimiento]\nanimaciones = true",
            &huge,
        ] {
            let result = Theme::import(bad);
            assert!(matches!(result, Err(SettingsError::Theme(_))), "{bad:.60}");
        }
        let mut theme = Theme::default();
        assert!(theme.set("otra.cosa", Some(1.into())).is_err());
        assert!(theme.set("fondo", Some(1.into())).is_err());
        assert!(theme.set("texto.tamano", Some(5.into())).is_err());
        assert_eq!(theme, Theme::default());
    }
}
