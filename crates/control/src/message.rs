use std::fmt;

use serde::{Deserialize, Serialize};

use crate::VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Host,
    #[serde(rename = "receptor")]
    Receiver,
}

/// Código de emparejamiento. No se puede imprimir por descuido.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PairingCode(String);

impl PairingCode {
    pub fn new(code: impl Into<String>) -> Self {
        Self(code.into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingCode(oculto)")
    }
}

/// Lo que cuenta un programa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Event {
    /// El host ya espera receptores, o el receptor va a conectarse.
    #[serde(rename = "listo")]
    Ready {
        papel: Role,
        direccion: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ancho: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alto: Option<u32>,
    },
    /// El host muestra este código durante unos segundos.
    #[serde(rename = "codigo")]
    Code {
        codigo: PairingCode,
        segundos: u64,
        intentos: u32,
        direccion: String,
    },
    /// El receptor necesita el código que muestra el host.
    #[serde(rename = "falta_codigo")]
    CodeNeeded,
    #[serde(rename = "emparejado")]
    Paired { nombre: String },
    #[serde(rename = "conectado")]
    Connected {
        nombre: String,
        /// Identidad del otro equipo, para aplicarle su propia configuración.
        #[serde(default)]
        huella: String,
        ancho: u32,
        alto: u32,
        hz: u32,
    },
    /// Con qué comprime el host. Llega al conectarse alguien y si la GPU falla.
    #[serde(rename = "codificador")]
    Encoder {
        nombre: String,
        gpu: bool,
        /// Por qué no se usa la GPU, si se intentó.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        motivo: Option<String>,
    },
    /// Cambió si el host puede mostrar su pantalla.
    #[serde(rename = "acceso")]
    Access { estado: Access },
    /// Terminó una sesión. El host sigue esperando al siguiente.
    #[serde(rename = "desconectado")]
    Disconnected { motivo: String },
    #[serde(rename = "estado")]
    Status(Status),
    /// Respuesta a un cambio de calidad.
    #[serde(rename = "calidad")]
    Quality {
        mbps: Option<u32>,
        hz: Option<u32>,
        /// Lo pedido que no se pudo cambiar, y por qué.
        sin_aplicar: Vec<NotApplied>,
    },
    #[serde(rename = "aviso")]
    Notice { mensaje: String },
    #[serde(rename = "error")]
    Error { mensaje: String },
    /// Lo último que se escribe.
    #[serde(rename = "fin")]
    End { motivo: String },
    /// De una versión más nueva: se ignora.
    #[serde(other, rename = "desconocido")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access {
    #[serde(rename = "abierto")]
    Open,
    /// La sesión está bloqueada: se envía negro.
    #[serde(rename = "bloqueada")]
    Locked,
    /// Después de un bloqueo, el sistema pregunta otra vez qué pantalla compartir.
    #[serde(rename = "preguntando")]
    Asking,
    /// De una versión más nueva.
    #[serde(other, rename = "desconocido")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotApplied {
    pub opcion: String,
    pub motivo: String,
}

/// Datos del último segundo de una sesión.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Status {
    pub cuadros_por_segundo: f64,
    /// En el host, imágenes que entregó el sistema, si se sabe. Con menos que las pedidas
    /// limita la captura, no el códec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entregados_por_segundo: Option<f64>,
    pub mbps: f64,
    /// En el host, desde que captura hasta que el receptor confirma. En el receptor,
    /// solo su parte. Falta si no se mostró nada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraso_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraso_p99_ms: Option<f64>,
    /// Desde que empezó la sesión.
    #[serde(default)]
    pub errores: u64,
    #[serde(default)]
    pub omitidos_codificar: u64,
    #[serde(default)]
    pub omitidos_red: u64,
    /// Mediana de cada etapa desde que empezó la sesión.
    #[serde(default)]
    pub etapas: Vec<StageTime>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageTime {
    pub nombre: String,
    pub ms: f64,
}

/// Lo que se le puede pedir a un programa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "orden", rename_all = "snake_case")]
pub enum Command {
    #[serde(rename = "parar")]
    Stop,
    #[serde(rename = "calidad")]
    Quality(QualityChange),
    /// El código que escribió el usuario en el receptor.
    #[serde(rename = "codigo")]
    Code { codigo: PairingCode },
}

/// Lo que falta no cambia.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QualityChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mbps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hz: Option<u32>,
    /// `auto` o `ANCHOxALTO`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolucion: Option<String>,
}

#[derive(Serialize)]
struct Line<'a, T> {
    v: u32,
    #[serde(flatten)]
    message: &'a T,
}

#[derive(Deserialize)]
struct Version {
    v: u32,
}

/// Una línea terminada, lista para escribir.
pub(crate) fn encode<T: Serialize>(message: &T) -> Option<String> {
    let line = Line {
        v: VERSION,
        message,
    };
    let mut text = serde_json::to_string(&line).ok()?;
    text.push('\n');
    Some(text)
}

/// El error no repite la línea: podría llevar un código.
pub(crate) fn decode<T: for<'de> Deserialize<'de>>(line: &str) -> Result<T, String> {
    let version: Version =
        serde_json::from_str(line).map_err(|_| "línea de control no válida".to_string())?;
    if version.v != VERSION {
        return Err(format!(
            "versión de control {} no admitida; se esperaba la {VERSION}",
            version.v
        ));
    }
    serde_json::from_str(line).map_err(|_| "mensaje de control no válido".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_de_las_lineas() {
        let change = QualityChange {
            mbps: Some(40),
            ..QualityChange::default()
        };
        for (command, text) in [
            (Command::Stop, "{\"v\":1,\"orden\":\"parar\"}\n"),
            (
                Command::Quality(change),
                "{\"v\":1,\"orden\":\"calidad\",\"mbps\":40}\n",
            ),
        ] {
            assert_eq!(encode(&command).unwrap(), text);
            assert_eq!(decode(text), Ok(command));
        }
        let event = Event::Status(Status {
            mbps: 1.5,
            ..Status::default()
        });
        let text = encode(&event).unwrap();
        assert!(text.starts_with("{\"v\":1,\"evento\":\"estado\""), "{text}");
        assert_eq!(decode(&text), Ok(event));
    }

    #[test]
    fn lo_nuevo_se_ignora_y_lo_absurdo_se_rechaza() {
        let newer = "{\"v\":1,\"evento\":\"holograma\",\"x\":1}";
        assert_eq!(decode::<Event>(newer), Ok(Event::Unknown));
        let newer = "{\"v\":1,\"evento\":\"acceso\",\"estado\":\"a_medias\"}";
        let estado = Access::Unknown;
        assert_eq!(decode::<Event>(newer), Ok(Event::Access { estado }));
        let extra = "{\"v\":1,\"orden\":\"parar\",\"ya\":true}";
        assert_eq!(decode::<Command>(extra), Ok(Command::Stop));
        for bad in [
            "",
            "parar",
            "{}",
            "{\"orden\":\"parar\"}",
            "{\"v\":2,\"orden\":\"parar\"}",
            "{\"v\":1,\"orden\":\"borrar\"}",
            "{\"v\":1,\"orden\":\"calidad\",\"mbps\":-1}",
        ] {
            assert!(decode::<Command>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn el_codigo_no_aparece_al_depurar_ni_en_errores() {
        let command = Command::Code {
            codigo: PairingCode::new("123456"),
        };
        assert!(!format!("{command:?}").contains("123456"));
        assert!(encode(&command).unwrap().contains("123456"));
        let broken = "{\"v\":1,\"orden\":\"codigo\",\"codigo\":123456}";
        assert!(!decode::<Command>(broken).unwrap_err().contains("123456"));
    }
}
