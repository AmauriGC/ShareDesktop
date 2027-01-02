use std::{
    ffi::OsString,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::Deserialize;
use sharedesktop_control::{
    Access, Command, Event, Launch, PairingCode, Program, QualityChange, Status,
};
use sharedesktop_security::{Capture, Peer, Permission, Store};
use sharedesktop_settings::{
    Base, HZ_OPTIONS, ImageOverrides, ImageSettings, MBPS_RANGE, Quality, Settings, SettingsFile,
    Stage, Theme, feature,
};
use sharedesktop_transport::parse_address;

use crate::{installed, photo};

const PHOTO_FILE: &str = "fondo.jpg";
/// Mover un control cambia el valor muchas veces: se guarda cuando se queda quieto.
const SAVE_DELAY: Duration = Duration::from_millis(500);
const MAX_MESSAGES: usize = 4;

/// Dónde está cada cosa. Las pruebas usan carpetas propias.
#[derive(Debug, Clone)]
pub struct Places {
    pub host: PathBuf,
    pub receiver: PathBuf,
    pub settings: PathBuf,
    pub data: PathBuf,
    /// Para los dos programas.
    pub env: Vec<(OsString, OsString)>,
    /// Opciones que se añaden siempre al receptor.
    pub receiver_args: Vec<OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub number: u32,
    pub name: String,
    pub size: (u32, u32),
    pub position: (i32, i32),
}

/// Lo que este equipo puede compartir.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub can_copy: bool,
    /// Añadir una pantalla que solo se ve en el otro equipo.
    pub can_extend: bool,
    /// `None` si la pantalla la elige la persona en el diálogo del sistema.
    pub screens: Option<Vec<Screen>>,
}

impl Offer {
    pub(crate) fn has_desktop(&self) -> bool {
        self.can_copy || self.can_extend
    }

    pub(crate) fn is_chosen_by_system(&self) -> bool {
        self.can_copy && self.screens.is_none()
    }
}

/// Qué pantalla se comparte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Which {
    Number(u32),
    System(Ask),
}

/// Lo que necesita permiso en el diálogo del sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Ask {
    /// La pantalla que se marque ahí.
    #[serde(rename = "elegir")]
    Choose,
    /// Una que no existía.
    #[serde(rename = "nueva")]
    New,
}

/// Lo que pide la página.
#[derive(Debug, Deserialize)]
#[serde(tag = "pide", rename_all = "snake_case")]
pub enum Request {
    /// Sin pantalla, se envía la imagen de prueba.
    Compartir {
        pantalla: Option<Which>,
        red: bool,
        emparejar: bool,
    },
    DetenerCompartir,
    RecordarPermiso {
        activa: bool,
    },
    OlvidarPermiso,
    Ver {
        huella: String,
    },
    Emparejar {
        direccion: String,
    },
    Codigo {
        codigo: PairingCode,
    },
    DetenerVer,
    Olvidar {
        huella: String,
    },
    Pantallas,
    /// Sin equipo, para todos.
    Imagen {
        equipo: Option<String>,
        calidad: Option<String>,
        mbps: Option<u32>,
        hz: Option<u32>,
    },
    ImagenComoTodos {
        equipo: String,
    },
    Gpu {
        activa: bool,
    },
    PantallaCompleta {
        activa: bool,
    },
    Funcion {
        id: String,
        activa: bool,
    },
    Base {
        base: String,
    },
    /// Sin valor, vuelve al del tema.
    Tema {
        clave: String,
        valor: Option<serde_json::Value>,
    },
    RestablecerTema,
    Importar {
        texto: String,
    },
    Foto {
        datos: String,
    },
    CerrarAviso {
        id: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub id: u64,
    pub is_error: bool,
    pub text: String,
}

#[derive(Debug)]
pub(crate) struct Code {
    pub code: PairingCode,
    pub attempts: u32,
    pub expires: Instant,
}

#[derive(Debug, Clone)]
pub(crate) struct Connected {
    pub name: String,
    pub fingerprint: String,
    pub size: (u32, u32),
    pub hz: u32,
}

/// Con qué comprime el host.
#[derive(Debug)]
pub(crate) struct Encoder {
    pub name: String,
    pub is_gpu: bool,
    /// Por qué no se usa la GPU, si se intentó.
    pub reason: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Sharing {
    program: Program,
    pub what: String,
    /// Es una pantalla nueva. Existe desde que se conecta el primer equipo.
    pub is_new_screen: bool,
    /// Lo que mide, si ya existe. Sigue aunque no haya nadie conectado.
    pub screen: Option<(u32, u32)>,
    /// El diálogo del sistema está esperando una respuesta.
    pub is_asking: bool,
    /// Si el host puede mostrar la pantalla elegida.
    pub access: Access,
    pub address: Option<String>,
    pub code: Option<Code>,
    pub peer: Option<Connected>,
    pub encoder: Option<Encoder>,
    pub status: Option<Status>,
    /// Calidad que ya tiene el programa.
    applied: (u32, u32),
    said_end: bool,
}

#[derive(Debug)]
pub(crate) struct Viewing {
    program: Program,
    pub address: String,
    /// Nombre del equipo, si ya se conoce.
    pub name: Option<String>,
    pub is_pairing: bool,
    /// El otro equipo ya aceptó el código.
    paired: bool,
    pub needs_code: bool,
    pub peer: Option<Connected>,
    pub status: Option<Status>,
    said_end: bool,
}

/// Estado de la aplicación. Al soltarlo, lo que esté en marcha termina.
pub struct App {
    pub(crate) places: Places,
    pub(crate) settings: Settings,
    file: Option<SettingsFile>,
    save_at: Option<Instant>,
    store: Option<Store>,
    pub(crate) peers: Vec<Peer>,
    pub(crate) offer: Offer,
    look: fn() -> Result<Offer, String>,
    pub(crate) sharing: Option<Sharing>,
    pub(crate) viewing: Option<Viewing>,
    pub(crate) messages: Vec<Message>,
    next_id: u64,
    /// Cambia cada vez que hay otra imagen de fondo.
    pub(crate) photo: u64,
    pub(crate) has_photo: bool,
}

impl App {
    /// `look` solo consulta qué se puede compartir: no captura ni pide permiso.
    pub fn new(places: Places, look: fn() -> Result<Offer, String>) -> Self {
        let mut app = Self {
            settings: Settings::default(),
            file: None,
            save_at: None,
            store: None,
            peers: Vec::new(),
            offer: Offer::default(),
            look,
            sharing: None,
            viewing: None,
            messages: Vec::new(),
            next_id: 1,
            photo: 0,
            has_photo: places.settings.join(PHOTO_FILE).exists(),
            places,
        };
        match SettingsFile::open(&app.places.settings) {
            Ok(loaded) => {
                app.settings = loaded.settings;
                app.file = Some(loaded.file);
                for warning in loaded.warnings {
                    app.say(false, warning);
                }
            }
            Err(error) => app.say(
                true,
                format!("{error}. Se usan los valores por defecto y los cambios no se guardarán"),
            ),
        }
        match Store::open(&app.places.data) {
            Ok(store) => app.store = Some(store),
            Err(error) => app.say(true, error.to_string()),
        }
        app.refresh_peers();
        app.refresh_screens();
        app
    }

    pub fn request(&mut self, request: Request) -> Result<(), String> {
        match request {
            Request::Compartir {
                pantalla,
                red,
                emparejar,
            } => self.share(pantalla, red, emparejar)?,
            Request::DetenerCompartir => self.sharing = None,
            Request::RecordarPermiso { activa } => {
                if !activa {
                    self.forget_permission()?;
                }
                self.settings.remember_permission = activa;
                self.changed();
            }
            Request::OlvidarPermiso => self.forget_permission()?,
            Request::Ver { huella } => {
                let peer = self
                    .peer(&huella)
                    .ok_or("ese equipo ya no está emparejado")?;
                let name = peer.name.clone();
                let address = peer
                    .address
                    .clone()
                    .ok_or("no se conoce la dirección de ese equipo; emparéjalo otra vez")?;
                self.watch(address, Some(name))?;
            }
            Request::Emparejar { direccion } => {
                let address = parse_address(direccion.trim())?;
                self.watch(address.to_string(), None)?;
            }
            Request::Codigo { codigo } => {
                let viewing = self
                    .viewing
                    .as_mut()
                    .ok_or("el emparejamiento ya terminó")?;
                viewing
                    .program
                    .send(&Command::Code { codigo })
                    .map_err(|_| "el emparejamiento ya terminó")?;
                viewing.needs_code = false;
            }
            Request::DetenerVer => self.viewing = None,
            Request::Olvidar { huella } => {
                let store = self
                    .store
                    .as_ref()
                    .ok_or("no se pudo abrir la lista de equipos")?;
                store.forget(&huella).map_err(|error| error.to_string())?;
                self.refresh_peers();
                if self.settings.peers.remove(&huella).is_some() {
                    self.changed();
                }
            }
            Request::Pantallas => self.refresh_screens(),
            Request::Imagen {
                equipo,
                calidad,
                mbps,
                hz,
            } => self.change_image(equipo, calidad.as_deref(), mbps, hz)?,
            Request::ImagenComoTodos { equipo } => {
                self.settings.peers.remove(&equipo);
                self.changed();
                self.apply_quality();
            }
            // El host elige con qué comprime al arrancar.
            Request::Gpu { activa } => {
                self.settings.gpu = activa;
                self.changed();
            }
            Request::PantallaCompleta { activa } => {
                self.settings.fullscreen = activa;
                self.changed();
            }
            Request::Funcion { id, activa } => {
                let known = feature(&id).is_some_and(|feature| feature.stage == Stage::Testing);
                if !known {
                    return Err("esa función no se puede cambiar".into());
                }
                self.settings.features.insert(id, activa);
                self.changed();
            }
            Request::Base { base } => {
                let base = Base::parse(&base).ok_or("ese tema no existe")?;
                self.settings.theme = self.settings.theme.with_base(base);
                self.changed();
            }
            Request::Tema { clave, valor } => {
                let value = valor
                    .map(|value| toml::Value::try_from(value).map_err(|error| error.to_string()))
                    .transpose()?;
                self.settings
                    .theme
                    .set(&clave, value)
                    .map_err(|error| error.to_string())?;
                self.changed();
            }
            Request::RestablecerTema => {
                self.settings.theme = Theme::default();
                self.changed();
            }
            Request::Importar { texto } => {
                self.settings.theme = Theme::import(&texto).map_err(|error| error.to_string())?;
                self.changed();
            }
            Request::Foto { datos } => {
                let bytes = photo::decode(&datos)?;
                let path = self.places.settings.join(PHOTO_FILE);
                fs::create_dir_all(&self.places.settings)
                    .and_then(|()| fs::write(&path, bytes))
                    .map_err(|error| format!("no se pudo guardar la imagen: {error}"))?;
                self.has_photo = true;
                self.photo += 1;
            }
            Request::CerrarAviso { id } => self.messages.retain(|message| message.id != id),
        }
        Ok(())
    }

    fn forget_permission(&self) -> Result<(), String> {
        self.store
            .as_ref()
            .ok_or("no se pudo abrir la carpeta de las claves")?
            .forget_capture_permissions()
            .map_err(|error| error.to_string())
    }

    /// Si hay un permiso para compartir sin que el sistema pregunte.
    pub(crate) fn has_permission(&self, what: Capture) -> bool {
        self.store
            .as_ref()
            .is_some_and(|store| store.has_capture_permission(what))
    }

    /// Imagen de fondo guardada, lista para la página.
    pub fn photo(&self) -> Result<String, String> {
        let bytes = fs::read(self.places.settings.join(PHOTO_FILE))
            .map_err(|_| "no hay ninguna imagen guardada".to_string())?;
        photo::encode(&bytes)
    }

    /// Atiende lo que cuentan los programas. Devuelve si hay algo nuevo que mostrar.
    pub fn tick(&mut self) -> bool {
        let mut news = false;
        while let Some(event) = self.sharing.as_ref().map(|sharing| sharing.program.poll()) {
            match event {
                Ok(Some(event)) => self.on_sharing(event),
                Ok(None) => break,
                Err(_) => {
                    if self.sharing.take().is_some_and(|sharing| !sharing.said_end) {
                        self.say(true, "El programa que comparte se cerró de golpe".into());
                    }
                }
            }
            news = true;
        }
        while let Some(event) = self.viewing.as_ref().map(|viewing| viewing.program.poll()) {
            match event {
                Ok(Some(event)) => self.on_viewing(event),
                Ok(None) => break,
                Err(_) => self.on_viewing_ended(),
            }
            news = true;
        }
        if self.save_at.is_some_and(|at| Instant::now() >= at) {
            self.save();
            news = true;
        }
        // La cuenta atrás del código se mueve sola.
        news || self
            .sharing
            .as_ref()
            .is_some_and(|sharing| sharing.code.is_some())
    }

    /// Detiene todo y guarda lo pendiente. Se llama al cerrar la ventana.
    pub fn close(&mut self) {
        self.sharing = None;
        self.viewing = None;
        if self.save_at.is_some() {
            self.save();
        }
    }

    pub(crate) fn peer(&self, fingerprint: &str) -> Option<&Peer> {
        self.peers
            .iter()
            .find(|peer| peer.fingerprint.to_hex() == fingerprint)
    }

    fn launch(&self, path: &PathBuf) -> Result<Launch, String> {
        installed::check_not_replaced()?;
        let mut launch = Launch::new(path);
        launch.env.clone_from(&self.places.env);
        Ok(launch)
    }

    fn share(&mut self, screen: Option<Which>, lan: bool, pair: bool) -> Result<(), String> {
        if self.sharing.is_some() {
            return Err("ya se está compartiendo; detenlo antes".into());
        }
        let image = self.settings.image;
        let mut launch = self
            .launch(&self.places.host)?
            .arg("--mbps")
            .arg(image.mbps().to_string())
            .arg("--hz")
            .arg(image.hz.to_string())
            .arg("--codificador")
            .arg(if self.settings.gpu { "auto" } else { "cpu" });
        let what = match screen {
            Some(Which::Number(number)) => {
                launch = launch.arg("--pantalla").arg(number.to_string());
                format!("la pantalla {number}")
            }
            Some(Which::System(ask)) => {
                let (option, what) = match ask {
                    Ask::Choose => ("elegir", "una pantalla"),
                    Ask::New => ("nueva", "una pantalla nueva"),
                };
                launch = launch.arg("--pantalla").arg(option);
                if self.settings.remember_permission {
                    launch = launch.arg("--recordar-permiso");
                }
                what.into()
            }
            None => {
                launch = launch.arg("--resolucion").arg("1920x1080");
                "una imagen de prueba".into()
            }
        };
        if lan {
            launch = launch.arg("--red");
        }
        // Sin nadie que pueda conectarse, compartir no serviría de nada.
        let nobody = !self
            .peers
            .iter()
            .any(|peer| peer.allows(Permission::CanViewUs));
        if pair || nobody {
            launch = launch.arg("--emparejar");
        }
        let program = launch.start().map_err(cannot_start)?;
        self.sharing = Some(Sharing {
            program,
            what,
            is_new_screen: screen == Some(Which::System(Ask::New)),
            screen: None,
            is_asking: matches!(screen, Some(Which::System(_))),
            access: Access::Open,
            address: None,
            code: None,
            peer: None,
            encoder: None,
            status: None,
            applied: (image.mbps(), image.hz),
            said_end: false,
        });
        Ok(())
    }

    /// Sin nombre, primero hay que emparejarse.
    fn watch(&mut self, address: String, name: Option<String>) -> Result<(), String> {
        if self.viewing.is_some() {
            return Err("ya se está viendo otro equipo; detenlo antes".into());
        }
        let mut launch = self
            .launch(&self.places.receiver)?
            .arg("--conectar")
            .arg(&address);
        let is_pairing = name.is_none();
        if is_pairing {
            launch = launch.arg("--emparejar");
        } else {
            if self.settings.fullscreen {
                launch = launch.arg("--pantalla-completa");
            }
            launch
                .args
                .extend(self.places.receiver_args.iter().cloned());
        }
        let program = launch.start().map_err(cannot_start)?;
        self.viewing = Some(Viewing {
            program,
            address,
            name,
            is_pairing,
            paired: false,
            needs_code: false,
            peer: None,
            status: None,
            said_end: false,
        });
        Ok(())
    }

    fn on_sharing(&mut self, event: Event) {
        let Some(sharing) = &mut self.sharing else {
            return;
        };
        match event {
            Event::Code {
                codigo,
                segundos,
                intentos,
                direccion,
            } => {
                sharing.is_asking = false;
                sharing.address = Some(direccion);
                sharing.code = Some(Code {
                    code: codigo,
                    attempts: intentos,
                    expires: Instant::now() + Duration::from_secs(segundos),
                });
            }
            Event::Paired { nombre } => {
                sharing.code = None;
                self.say(
                    false,
                    format!("Emparejado con {nombre}. Ya puede ver esta pantalla"),
                );
                self.refresh_peers();
            }
            Event::Ready { direccion, .. } => {
                sharing.is_asking = false;
                sharing.address = Some(direccion);
            }
            Event::Access { estado } => sharing.access = estado,
            Event::Connected {
                nombre,
                huella,
                ancho,
                alto,
                hz,
            } => {
                if sharing.is_new_screen {
                    sharing.screen = Some((ancho, alto));
                }
                sharing.peer = Some(Connected {
                    name: nombre,
                    fingerprint: huella,
                    size: (ancho, alto),
                    hz,
                });
                self.apply_quality();
            }
            Event::Disconnected { motivo } => {
                sharing.status = None;
                sharing.encoder = None;
                let text = match sharing.peer.take() {
                    Some(peer) => format!("{} dejó de ver la pantalla: {motivo}", peer.name),
                    None => format!("Una conexión no se completó: {motivo}"),
                };
                self.say(false, text);
            }
            Event::Encoder {
                nombre,
                gpu,
                motivo,
            } => {
                sharing.encoder = Some(Encoder {
                    name: nombre,
                    is_gpu: gpu,
                    reason: motivo,
                });
            }
            Event::Status(status) => sharing.status = Some(status),
            Event::Quality {
                hz, sin_aplicar, ..
            } => {
                if let (Some(peer), Some(hz)) = (&mut sharing.peer, hz) {
                    peer.hz = hz;
                }
                for item in sin_aplicar {
                    self.say(
                        false,
                        format!("No se cambió {}: {}", item.opcion, item.motivo),
                    );
                }
            }
            Event::Notice { mensaje } => self.say(false, mensaje),
            Event::Error { mensaje } => self.say(true, mensaje),
            Event::End { .. } => sharing.said_end = true,
            Event::CodeNeeded | Event::Unknown => {}
        }
    }

    fn on_viewing(&mut self, event: Event) {
        let Some(viewing) = &mut self.viewing else {
            return;
        };
        match event {
            Event::CodeNeeded => viewing.needs_code = true,
            Event::Paired { nombre } => {
                viewing.paired = true;
                viewing.name = Some(nombre.clone());
                self.say(false, format!("Emparejado con {nombre}"));
                self.refresh_peers();
            }
            Event::Connected {
                nombre,
                huella,
                ancho,
                alto,
                hz,
            } => {
                viewing.peer = Some(Connected {
                    name: nombre,
                    fingerprint: huella,
                    size: (ancho, alto),
                    hz,
                });
            }
            Event::Status(status) => viewing.status = Some(status),
            Event::Notice { mensaje } => self.say(false, mensaje),
            Event::Error { mensaje } => self.say(true, mensaje),
            Event::End { motivo } => {
                viewing.said_end = true;
                if viewing.peer.is_some() && motivo != "error" {
                    self.say(false, format!("Se dejó de ver la otra pantalla: {motivo}"));
                }
            }
            _ => {}
        }
    }

    /// Emparejar y ver son dos programas seguidos: al acabar el primero empieza el otro.
    fn on_viewing_ended(&mut self) {
        let Some(ended) = self.viewing.take() else {
            return;
        };
        if !ended.said_end {
            self.say(
                true,
                "El programa que muestra la pantalla se cerró de golpe".into(),
            );
        }
        if ended.paired
            && let Err(error) = self.watch(ended.address, ended.name)
        {
            self.say(true, error);
        }
    }

    fn change_image(
        &mut self,
        peer: Option<String>,
        quality: Option<&str>,
        mbps: Option<u32>,
        hz: Option<u32>,
    ) -> Result<(), String> {
        let quality = match quality {
            Some(id) => Some(Quality::parse(id).ok_or("esa calidad no existe")?),
            // Elegir los Mbps es elegir la calidad personalizada.
            None => mbps.map(|_| Quality::Custom),
        };
        if mbps.is_some_and(|mbps| !MBPS_RANGE.contains(&mbps))
            || hz.is_some_and(|hz| !HZ_OPTIONS.contains(&hz))
        {
            return Err("ese valor no está permitido".into());
        }
        match peer {
            Some(fingerprint) => {
                if self.peer(&fingerprint).is_none() {
                    return Err("ese equipo ya no está emparejado".into());
                }
                let changes = self.settings.peers.entry(fingerprint).or_default();
                *changes = merge(*changes, quality, mbps, hz);
            }
            None => {
                let image = self.settings.image;
                let changes = merge(ImageOverrides::from(image), quality, mbps, hz);
                self.settings.image = image.with(&changes);
            }
        }
        self.changed();
        self.apply_quality();
        Ok(())
    }

    /// Calidad que toca al equipo conectado, o a todos si no hay ninguno.
    fn apply_quality(&mut self) {
        let Some(sharing) = &mut self.sharing else {
            return;
        };
        let image: ImageSettings = match &sharing.peer {
            Some(peer) => self.settings.image_for(&peer.fingerprint),
            None => self.settings.image,
        };
        let wanted = (image.mbps(), image.hz);
        if wanted == sharing.applied {
            return;
        }
        let change = QualityChange {
            mbps: Some(wanted.0),
            hz: Some(wanted.1),
            resolucion: None,
        };
        // Si falla es que está terminando, y ya se avisará de eso.
        if sharing.program.send(&Command::Quality(change)).is_ok() {
            sharing.applied = wanted;
        }
    }

    fn refresh_peers(&mut self) {
        let Some(store) = &self.store else { return };
        match store.peers() {
            Ok(peers) => self.peers = peers,
            Err(error) => self.say(true, error.to_string()),
        }
    }

    fn refresh_screens(&mut self) {
        match (self.look)() {
            Ok(offer) => self.offer = offer,
            Err(error) => self.say(true, format!("No se pudieron ver las pantallas: {error}")),
        }
    }

    fn changed(&mut self) {
        self.save_at = Some(Instant::now() + SAVE_DELAY);
    }

    fn save(&mut self) {
        self.save_at = None;
        if let Some(file) = &mut self.file
            && let Err(error) = file.save(&self.settings)
        {
            self.say(true, error.to_string());
        }
    }

    fn say(&mut self, is_error: bool, text: String) {
        let text = for_people(&text);
        // Repetido, solo se mueve al final.
        self.messages.retain(|message| message.text != text);
        if self.messages.len() == MAX_MESSAGES {
            self.messages.remove(0);
        }
        self.messages.push(Message {
            id: self.next_id,
            is_error,
            text,
        });
        self.next_id += 1;
    }
}

fn merge(
    old: ImageOverrides,
    quality: Option<Quality>,
    mbps: Option<u32>,
    hz: Option<u32>,
) -> ImageOverrides {
    ImageOverrides {
        quality: quality.or(old.quality),
        custom_mbps: mbps.or(old.custom_mbps),
        hz: hz.or(old.hz),
        ..old
    }
}

fn cannot_start(error: std::io::Error) -> String {
    format!("no se pudo abrir el programa que hace falta: {error}")
}

/// Los programas también se usan desde la terminal y sus mensajes nombran opciones que
/// aquí no existen.
fn for_people(text: &str) -> String {
    const CHANGES: &[(&str, &str)] = &[
        ("; usa --emparejar en los dos", ". Emparéjalos desde Inicio"),
        (
            "empareja otra vez con --emparejar",
            "emparéjalo otra vez desde Inicio",
        ),
        (
            "Indica la dirección con --red DIRECCIÓN",
            "Conéctate a una red y vuelve a probar",
        ),
        (
            "; pide otro en el host",
            ". Vuelve a empezar en los dos equipos",
        ),
    ];
    let mut text = text.to_string();
    for (from, to) in CHANGES {
        text = text.replace(from, to);
    }
    // Las frases de los programas empiezan en minúscula.
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_mensajes_no_hablan_de_opciones_de_la_terminal() {
        let text = "ese host no está emparejado con este equipo; usa --emparejar en los dos";
        let shown = for_people(text);
        assert_eq!(
            shown,
            "Ese host no está emparejado con este equipo. Emparéjalos desde Inicio"
        );
        assert_eq!(for_people(""), "");
    }

    #[test]
    fn lo_que_pide_la_pagina_se_valida() {
        let parse = |text| serde_json::from_str::<Request>(text);
        assert!(
            parse(r#"{"pide":"compartir","pantalla":null,"red":false,"emparejar":true}"#).is_ok()
        );
        for good in [
            r#"{"pide":"compartir","pantalla":2,"red":true,"emparejar":false}"#,
            r#"{"pide":"compartir","pantalla":"elegir","red":true,"emparejar":false}"#,
            r#"{"pide":"compartir","pantalla":"nueva","red":true,"emparejar":false}"#,
        ] {
            assert!(parse(good).is_ok(), "{good}");
        }
        assert!(parse(r#"{"pide":"detener_compartir"}"#).is_ok());
        for bad in [
            r#"{"pide":"ejecutar","programa":"x"}"#,
            r#"{"pide":"compartir","pantalla":-1,"red":false,"emparejar":true}"#,
            r#"{"pide":"compartir","pantalla":"otra","red":false,"emparejar":true}"#,
            r#"{"pide":"imagen","mbps":"muchos"}"#,
            "{}",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
