use std::time::Instant;

use serde_json::{Value, json};
use sharedesktop_control::Status;
use sharedesktop_security::{Capture, Permission};
use sharedesktop_settings::{
    Background, Base, Color, FEATURES, Font, HZ_OPTIONS, ImageSettings, Look, MAX_TRANSPARENCY,
    MBPS_RANGE, Menu, Motion, Quality, Resolution, Side, Spacing, System, contrast,
};

use crate::{
    App,
    app::{Connected, Sharing, Viewing},
};

/// Contraste mínimo del texto normal y del secundario, según WCAG.
const MIN_TEXT: f64 = 4.5;
const MIN_MUTED: f64 = 3.0;

impl App {
    /// Todo lo que la página necesita. Los textos de otros equipos van tal cual: es la
    /// página la que nunca los trata como HTML.
    pub fn view(&self) -> Value {
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "compartiendo": self.sharing.as_ref().map(sharing),
            "viendo": self.viewing.as_ref().map(viewing),
            "equipos": self.peers.iter().map(|peer| {
                let fingerprint = peer.fingerprint.to_hex();
                let is_self_connected = |peer: &Option<Connected>| {
                    peer.as_ref().is_some_and(|peer| peer.fingerprint == fingerprint)
                };
                json!({
                    "huella": fingerprint,
                    "corta": peer.fingerprint.to_string(),
                    "nombre": peer.name,
                    "direccion": peer.address,
                    "puede_verme": peer.allows(Permission::CanViewUs),
                    "puedo_verlo": peer.allows(Permission::WeCanView),
                    "me_ve": self.sharing.as_ref().is_some_and(|s| is_self_connected(&s.peer)),
                    "lo_veo": self.viewing.as_ref().is_some_and(|v| is_self_connected(&v.peer)),
                    "imagen": self.settings.peers.get(&fingerprint)
                        .filter(|changes| !changes.is_empty())
                        .map(|_| image(&self.settings.image_for(&fingerprint))),
                })
            }).collect::<Vec<_>>(),
            // La imagen de prueba se puede enviar siempre.
            "comparte_escritorio": self.offer.has_desktop(),
            "pantalla_nueva": self.offer.can_extend,
            "elige_sistema": self.offer.is_chosen_by_system(),
            "permiso": {
                "recordar": self.settings.remember_permission,
                "guardado": self.has_permission(Capture::Copy),
                "guardado_nueva": self.has_permission(Capture::NewScreen),
            },
            "pantallas": self.offer.screens.iter().flatten().map(|screen| json!({
                "numero": screen.number,
                "nombre": screen.name,
                "ancho": screen.size.0,
                "alto": screen.size.1,
                "x": screen.position.0,
                "y": screen.position.1,
            })).collect::<Vec<_>>(),
            "imagen": image(&self.settings.image),
            "calidades": Quality::ALL.map(|quality| json!({
                "id": quality.id(),
                "mbps": quality.mbps(),
            })),
            "mbps": [MBPS_RANGE.start(), MBPS_RANGE.end()],
            "frecuencias": HZ_OPTIONS,
            "resoluciones": Resolution::OPTIONS,
            "gpu": {
                "activa": self.settings.gpu,
                "existe": System::current() == System::Windows,
            },
            "pantalla_completa": self.settings.fullscreen,
            "funciones": FEATURES.iter().map(|feature| {
                let mut value = json!(feature);
                value["activa"] = self.settings.is_on(feature.id).into();
                value["existe"] = feature.exists_on(System::current()).into();
                value
            }).collect::<Vec<_>>(),
            "tema": theme(&self.settings.theme.look(), self.has_photo),
            "tema_texto": self.settings.theme.export().unwrap_or_default(),
            "foto": self.has_photo.then_some(self.photo),
            "temas": Base::ALL.iter().map(|base| json!({
                "id": base.id(),
                "colores": base.palette(),
            })).collect::<Vec<_>>(),
            "opciones": {
                "transparencia_maxima": MAX_TRANSPARENCY,
                "letras": Font::ALL,
                "espaciados": Spacing::ALL.iter().map(|spacing| json!({
                    "id": spacing.id(),
                    "valor": spacing.pixels(),
                })).collect::<Vec<_>>(),
                "menus": Menu::ALL,
                "lados": Side::ALL,
                "animaciones": Motion::ALL,
            },
            "avisos": self.messages.iter().map(|message| json!({
                "id": message.id,
                "error": message.is_error,
                "texto": message.text,
            })).collect::<Vec<_>>(),
        })
    }
}

fn image(image: &ImageSettings) -> Value {
    json!({
        "calidad": image.quality.id(),
        "mbps": image.mbps(),
        "hz": image.hz,
        "resolucion": image.resolution,
    })
}

fn sharing(sharing: &Sharing) -> Value {
    json!({
        "que": sharing.what,
        "nueva": sharing.is_new_screen,
        "pantalla": sharing.screen.map(|(width, height)| json!({
            "ancho": width,
            "alto": height,
        })),
        "preguntando": sharing.is_asking,
        "acceso": sharing.access,
        "direccion": sharing.address,
        "codigo": sharing.code.as_ref().map(|code| json!({
            "texto": code.code.reveal(),
            "intentos": code.attempts,
            "segundos": code.expires.saturating_duration_since(Instant::now()).as_secs(),
        })),
        "equipo": sharing.peer.as_ref().map(connected),
        "codificador": sharing.encoder.as_ref().map(|encoder| json!({
            "nombre": encoder.name,
            "gpu": encoder.is_gpu,
            "motivo": encoder.reason,
        })),
        "estado": sharing.status.as_ref().map(status),
    })
}

fn viewing(viewing: &Viewing) -> Value {
    json!({
        "direccion": viewing.address,
        "nombre": viewing.name,
        "emparejando": viewing.is_pairing,
        "falta_codigo": viewing.needs_code,
        "equipo": viewing.peer.as_ref().map(connected),
        "estado": viewing.status.as_ref().map(status),
    })
}

fn connected(peer: &Connected) -> Value {
    json!({
        "nombre": peer.name,
        "ancho": peer.size.0,
        "alto": peer.size.1,
        "hz": peer.hz,
    })
}

fn status(status: &Status) -> Value {
    json!(status)
}

fn theme(look: &Look, has_photo: bool) -> Value {
    let mut value = json!(look);
    let limit = max_transparency(look, has_photo);
    value["transparencia_real"] = look.transparency.min(limit).into();
    value["transparencia_limite"] = limit.into();
    value
}

/// Hasta dónde se puede aclarar un panel sin que su texto deje de leerse sobre lo que
/// tenga detrás.
fn max_transparency(look: &Look, has_photo: bool) -> u32 {
    const BLACK: Color = Color([0; 3]);
    const WHITE: Color = Color([255; 3]);
    let behind = match look.background {
        // Los tonos más oscuro y más claro del dibujo.
        Background::Landscape => vec![Color([0x23, 0x27, 0x41]), Color([0xff, 0xe3, 0xb5])],
        // De una foto no se sabe nada.
        Background::Photo if has_photo => vec![BLACK, WHITE],
        Background::Color | Background::Photo => vec![look.colors.background],
    };
    let is_readable = |transparency: u32| {
        behind.iter().all(|&behind| {
            let panel = blend(look.colors.surface, behind, transparency);
            contrast(look.colors.ink, panel) >= MIN_TEXT
                && contrast(look.colors.muted, panel) >= MIN_MUTED
        })
    };
    (0..=MAX_TRANSPARENCY)
        .rev()
        .step_by(5)
        .find(|&transparency| is_readable(transparency))
        .unwrap_or(0)
}

/// Color que se ve de `front` con esa transparencia, en %, sobre `behind`.
fn blend(front: Color, behind: Color, transparency: u32) -> Color {
    let mut mixed = front.0;
    for (value, behind) in mixed.iter_mut().zip(behind.0) {
        let sum = u32::from(*value) * (100 - transparency) + u32::from(behind) * transparency;
        *value = (sum / 100) as u8;
    }
    Color(mixed)
}

#[cfg(test)]
mod tests {
    use sharedesktop_settings::Theme;

    use super::*;

    #[test]
    fn la_transparencia_nunca_impide_leer() {
        for &base in Base::ALL {
            for &background in Background::ALL {
                let mut theme = Theme::default().with_base(base);
                theme.background = Some(background);
                theme.transparency = Some(MAX_TRANSPARENCY);
                let look = theme.look();
                let limit = max_transparency(&look, true);
                for behind in [Color([0; 3]), Color([255; 3])] {
                    if background == Background::Photo {
                        let panel = blend(look.colors.surface, behind, limit);
                        assert!(contrast(look.colors.ink, panel) >= MIN_TEXT, "{base:?}");
                    }
                }
                // Sobre su propio color no hace falta limitar nada.
                if background == Background::Color {
                    assert_eq!(limit, MAX_TRANSPARENCY, "{base:?}");
                }
            }
        }
    }
}
