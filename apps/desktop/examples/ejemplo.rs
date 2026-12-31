//! Prepara una copia de la página con datos inventados, para verla en un navegador sin
//! abrir la aplicación ni compartir nada:
//!
//! `cargo run -p sharedesktop --example ejemplo -- CARPETA`
//!
//! Después se abre `CARPETA/index.html#inicio`, o `#imagen`, `#estado`…

#![allow(clippy::unwrap_used)]

use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use sharedesktop::{App, Places, Screen};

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
        Ok(vec![
            screen(1, (1920, 1200), (0, 0)),
            screen(2, (1920, 1080), (1920, 60)),
        ])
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
    let mut themes = serde_json::Map::new();
    let bases: Vec<Value> = app.view()["temas"].as_array().unwrap().clone();
    for base in &bases {
        let id = base["id"].as_str().unwrap();
        let request = json!({"pide": "base", "base": id});
        app.request(serde_json::from_value(request).unwrap())
            .unwrap();
        for background in ["color", "paisaje"] {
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

/// Hace de aplicación. `?tema=noche-paisaje&caso=codigo` elige qué se ve.
const SCRIPT: &str = r#"'use strict';
{
const opciones = new URLSearchParams(location.search);
const vista = @VISTA@;
const temas = @TEMAS@;
vista.tema = temas[opciones.get('tema') || 'mono-color'];
const equipo = (huella, nombre, datos) => ({ huella, corta: huella, nombre, direccion: '192.0.2.10:7420', puede_verme: true, puedo_verlo: true, me_ve: false, lo_veo: false, imagen: null, ...datos });
const conectado = { nombre: 'Portátil del salón', ancho: 1920, alto: 1200, hz: 60 };
const estado = (nombres, base) => ({ cuadros_por_segundo: 59.8, mbps: 12.4, retraso_ms: 18.2, retraso_p99_ms: 27.9, errores: 0, omitidos_codificar: 2, omitidos_red: 0, etapas: nombres.map((nombre, i) => ({ nombre, ms: base[i] })) });
vista.equipos = [equipo('a', 'Portátil del salón', { imagen: vista.imagen }), equipo('b', '<img src=x onerror=alert(1)><b>Equipo</b>', { puede_verme: false }), equipo('c', 'UnNombreLarguísimoSinEspaciosQueNoDeberíaRomperLaVentanaDeNingunaManera', { puedo_verlo: false })];
const casos = {
  nada() {},
  vacio() { vista.equipos = []; },
  codigo() { vista.compartiendo = { que: 'la pantalla 1', direccion: '192.0.2.20:7420', codigo: { texto: '123456', intentos: 3, segundos: 94 }, equipo: null, estado: null }; },
  escribir() { vista.viendo = { direccion: '192.0.2.10:7420', emparejando: true, falta_codigo: true, equipo: null, estado: null }; },
  activo() {
    vista.equipos[0].me_ve = true;
    vista.compartiendo = { que: 'la pantalla 1', direccion: '192.0.2.20:7420', codigo: null, equipo: conectado, codificador: { nombre: 'OpenH264 (procesador)', gpu: false, motivo: 'la GPU falló: no respondió a tiempo' }, estado: estado(['capturar', 'convertir', 'codificar', 'enviar', 'red', 'total'], [1.1, 0.9, 6.3, 0.2, 3.4, 18.2]) };
    vista.viendo = { direccion: '192.0.2.10:7420', emparejando: false, falta_codigo: false, equipo: conectado, estado: estado(['decodificar', 'convertir', 'dibujar', 'en receptor'], [2.6, 2.5, 0.7, 7.1]) };
    vista.avisos = [{ id: 1, error: true, texto: 'El código no coincide. <script>alert(1)</script>' }];
  },
};
casos[opciones.get('caso') || 'nada']();
window.__TAURI__ = { core: {
  Channel: class {},
  invoke: async (nombre, { orden } = {}) => {
    if (nombre === 'pedir') { (window.pedidos ||= []).push(orden); if (orden.pide === 'base') vista.tema = temas[`${orden.base}-color`]; }
    return structuredClone(vista);
  },
} };
}
"#;
