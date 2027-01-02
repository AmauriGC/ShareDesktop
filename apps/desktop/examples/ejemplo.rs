//! Prepara una copia de la página con datos inventados, para verla en un navegador sin
//! abrir la aplicación ni compartir nada:
//!
//! `cargo run -p sharedesktop --example ejemplo -- CARPETA`
//!
//! Después se abre `CARPETA/index.html#inicio`, o `#imagen`, `#estado`…

#![allow(clippy::unwrap_used)]

use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use sharedesktop::{App, Offer, Places, Screen};

fn main() {
    let target = PathBuf::from(std::env::args().nth(1).expect_or_exit());
    let ui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    fs::create_dir_all(target.join("letras")).unwrap();
    for name in ["", "letras"] {
        for entry in fs::read_dir(ui.join(name)).unwrap().map(Result::unwrap) {
            if entry.file_type().unwrap().is_file() {
                fs::copy(entry.path(), target.join(name).join(entry.file_name())).unwrap();
            }
        }
    }
    let data = target.join("datos");
    let screens = || {
        let screen = |number, size, position| Screen {
            number,
            name: format!("Pantalla {number}"),
            size,
            position,
        };
        Ok(Offer {
            can_copy: true,
            can_extend: false,
            screens: Some(vec![
                screen(1, (1920, 1200), (0, 0)),
                screen(2, (1920, 1080), (1920, 60)),
            ]),
        })
    };
    let mut app = App::new(
        Places {
            host: "no-hay".into(),
            receiver: "no-hay".into(),
            settings: data.join("config"),
            data: data.join("claves"),
            env: Vec::new(),
            receiver_args: Vec::new(),
        },
        screens,
    );
    // Solo las medidas de un JPEG: basta para que la aplicación cuente con una imagen.
    // La que se ve la dibuja el propio ejemplo.
    let photo = format!("data:image/jpeg;base64,{PHOTO_HEADER}");
    let request = json!({"pide": "foto", "datos": photo});
    app.request(serde_json::from_value(request).unwrap())
        .unwrap();
    let mut themes = serde_json::Map::new();
    let bases: Vec<Value> = app.view()["temas"].as_array().unwrap().clone();
    for base in &bases {
        let id = base["id"].as_str().unwrap();
        let request = json!({"pide": "base", "base": id});
        app.request(serde_json::from_value(request).unwrap())
            .unwrap();
        for background in ["color", "paisaje", "foto"] {
            let request = json!({"pide": "tema", "clave": "fondo.tipo", "valor": background});
            app.request(serde_json::from_value(request).unwrap())
                .unwrap();
            themes.insert(format!("{id}-{background}"), app.view()["tema"].clone());
        }
    }
    let script = SCRIPT
        .replace("@VISTA@", &app.view().to_string())
        .replace("@TEMAS@", &Value::Object(themes).to_string());
    fs::write(target.join("ejemplo.js"), script).unwrap();
    let page = fs::read_to_string(ui.join("index.html")).unwrap();
    let tag = "<script src=\"ejemplo.js\" defer></script>\n<script src=\"iconos.js\"";
    let page = page.replace("<script src=\"iconos.js\"", tag);
    fs::write(target.join("index.html"), page).unwrap();
}

trait OrExit {
    fn expect_or_exit(self) -> String;
}

impl OrExit for Option<String> {
    fn expect_or_exit(self) -> String {
        self.unwrap_or_else(|| {
            eprintln!("Falta la carpeta donde dejar la copia");
            std::process::exit(2);
        })
    }
}

const PHOTO_HEADER: &str = "/9j/4AAEAQL/wAALCABkAKABAREA";

/// Hace de aplicación. Con `&sistema=linux`, como en GNOME, donde la pantalla se elige en
/// el diálogo; con `&sistema=otro`, como donde no se puede compartir el escritorio. `?tema=noche-paisaje&caso=codigo` elige qué se ve. Con
/// `?tema=mono-foto&foto=clara`, también la imagen: oscura, clara o detalle.
const SCRIPT: &str = r#"'use strict';
{
const opciones = new URLSearchParams(location.search);
const vista = @VISTA@;
const temas = @TEMAS@;
vista.tema = temas[opciones.get('tema') || 'mono-color'];
vista.comparte_escritorio = opciones.get('sistema') !== 'otro';
vista.elige_sistema = opciones.get('sistema') === 'linux';
vista.pantalla_nueva = vista.elige_sistema;
vista.permiso = { recordar: opciones.has('recordar'), guardado: opciones.has('recordar'), guardado_nueva: false };
if (vista.elige_sistema || !vista.comparte_escritorio) vista.pantallas = [];
const equipo = (huella, nombre, datos) => ({ huella, corta: huella, nombre, direccion: '192.0.2.10:7420', puede_verme: true, puedo_verlo: true, me_ve: false, lo_veo: false, imagen: null, ...datos });
const conectado = { nombre: 'Portátil del salón', ancho: 1920, alto: 1200, hz: 60 };
const estado = (nombres, base) => ({ cuadros_por_segundo: 43.8, entregados_por_segundo: 44.1, mbps: 12.4, retraso_ms: 18.2, retraso_p99_ms: 27.9, errores: 0, omitidos_codificar: 2, omitidos_red: 0, etapas: nombres.map((nombre, i) => ({ nombre, ms: base[i] })) });
vista.equipos = [equipo('a', 'Portátil del salón', { imagen: vista.imagen }), equipo('b', '<img src=x onerror=alert(1)><b>Equipo</b>', { puede_verme: false }), equipo('c', 'UnNombreLarguísimoSinEspaciosQueNoDeberíaRomperLaVentanaDeNingunaManera', { puedo_verlo: false })];
const casos = {
  nada() {},
  vacio() { vista.equipos = []; },
  codigo() { vista.compartiendo = { que: 'la pantalla 1', direccion: '192.0.2.20:7420', codigo: { texto: '123456', intentos: 3, segundos: 94 }, equipo: null, estado: null }; },
  preguntando() { vista.compartiendo = { que: 'una pantalla', preguntando: true, direccion: null, codigo: null, equipo: null, estado: null }; },
  bloqueada() { casos.activo(); vista.viendo = null; vista.compartiendo.acceso = 'bloqueada'; },
  otra_vez() { casos.activo(); vista.viendo = null; vista.compartiendo.acceso = 'preguntando'; },
  nueva_espera() { vista.compartiendo = { que: 'una pantalla nueva', nueva: true, direccion: '192.0.2.20:7420', codigo: null, equipo: null, estado: null }; },
  nueva() { casos.activo(); vista.viendo = null; vista.avisos = []; Object.assign(vista.compartiendo, { nueva: true, pantalla: { ancho: 1920, alto: 1200 } }); },
  nueva_sola() { casos.nueva(); vista.compartiendo.equipo = null; vista.compartiendo.estado = null; },
  nueva_bloqueada() { casos.nueva(); vista.compartiendo.acceso = 'bloqueada'; },
  conectando() { vista.viendo = { direccion: '192.0.2.10:7420', nombre: 'Portátil del salón', emparejando: false, falta_codigo: false, equipo: null, estado: null }; },
  escribir() { vista.viendo = { direccion: '192.0.2.10:7420', emparejando: true, falta_codigo: true, equipo: null, estado: null }; },
  activo() {
    vista.equipos[0].me_ve = true;
    vista.compartiendo = { que: 'la pantalla 1', direccion: '192.0.2.20:7420', codigo: null, equipo: conectado, codificador: { nombre: 'OpenH264 (procesador)', gpu: false, motivo: 'la GPU falló: no respondió a tiempo' }, estado: estado(['capturar', 'convertir', 'codificar', 'enviar', 'red', 'total'], [1.1, 0.9, 6.3, 0.2, 3.4, 18.2]) };
    vista.viendo = { direccion: '192.0.2.10:7420', emparejando: false, falta_codigo: false, equipo: conectado, estado: estado(['decodificar', 'convertir', 'dibujar', 'en receptor'], [2.6, 2.5, 0.7, 7.1]) };
    vista.avisos = [{ id: 1, error: true, texto: 'El código no coincide. <script>alert(1)</script>' }];
  },
};
casos[opciones.get('caso') || 'nada']();
function dibujarFoto(cual) {
  const lienzo = Object.assign(document.createElement('canvas'), { width: 1600, height: 1000 });
  const d = lienzo.getContext('2d');
  const [arriba, abajo] = { oscura: ['#0b1026', '#3a1c4a'], clara: ['#f7f1e3', '#bfe0f2'], detalle: ['#808080', '#808080'] }[cual];
  const cielo = d.createLinearGradient(0, 0, 0, 1000);
  cielo.addColorStop(0, arriba);
  cielo.addColorStop(1, abajo);
  d.fillStyle = cielo;
  d.fillRect(0, 0, 1600, 1000);
  let semilla = 7;
  const azar = (n) => { semilla = (semilla * 16807) % 2147483647; return semilla % n; };
  for (let i = 0; i < (cual === 'detalle' ? 9000 : 40); i++) {
    const lado = cual === 'detalle' ? 6 + azar(70) : 40 + azar(160);
    d.fillStyle = cual === 'detalle' ? `hsl(${azar(360)} ${azar(100)}% ${azar(100)}%)` : `hsl(${cual === 'clara' ? 30 + azar(30) : 220 + azar(80)} 80% ${cual === 'clara' ? 75 + azar(20) : 15 + azar(20)}%)`;
    d.fillRect(azar(1600) - lado / 2, azar(1000) - lado / 2, lado, lado);
  }
  return lienzo.toDataURL('image/jpeg', 0.9);
}
window.__TAURI__ = { core: {
  Channel: class {},
  invoke: async (nombre, { orden } = {}) => {
    if (nombre === 'foto') return dibujarFoto(opciones.get('foto') || 'oscura');
    if (nombre === 'licencias') return Array.from({ length: 400 }, (_, i) => `Línea ${i + 1} <b>de ejemplo</b>`).join('\n');
    if (nombre === 'pedir') { (window.pedidos ||= []).push(orden); if (orden.pide === 'base') vista.tema = temas[`${orden.base}-color`]; }
    return structuredClone(vista);
  },
} };
}
"#;
