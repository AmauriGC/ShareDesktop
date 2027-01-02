// Sin esto, en Windows se abriría una terminal junto a la ventana.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    error::Error,
    process::ExitCode,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use serde_json::Value;
use sharedesktop::{App, Offer, Places, Request, Reservation, Screen, licenses, reserve};
use sharedesktop_host::screen_capture;
use sharedesktop_video::Kind;
use tauri::{Context, RunEvent, State, Url, WebviewUrl, WebviewWindowBuilder, ipc::Channel};

const TICK: Duration = Duration::from_millis(200);
/// Lo que dura el aviso de que ya estaba abierta.
const REPEATED_NOTICE: Duration = Duration::from_secs(8);

/// La aplicación y las páginas que quieren enterarse de sus cambios.
#[derive(Clone)]
struct Shared(Arc<Mutex<Inner>>);

struct Inner {
    app: App,
    pages: Vec<Channel<Value>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// La página ya está lista: recibe el estado ahora y cada vez que cambie.
#[tauri::command(async)]
fn conectar(shared: State<'_, Shared>, canal: Channel<Value>) -> Value {
    let mut inner = shared.lock();
    // Al recargar, la página anterior ya no existe.
    inner.pages.clear();
    inner.pages.push(canal);
    inner.app.view()
}

/// Lo que el usuario pidió. Devuelve el estado que resulta, o por qué no se pudo.
#[tauri::command(async)]
fn pedir(shared: State<'_, Shared>, orden: Request) -> Result<Value, String> {
    let mut inner = shared.lock();
    inner.app.request(orden)?;
    Ok(inner.app.view())
}

/// La imagen de fondo va aparte: pesa demasiado para enviarla con cada cambio.
#[tauri::command(async)]
fn foto(shared: State<'_, Shared>) -> Result<String, String> {
    shared.lock().app.photo()
}

/// Los avisos de licencia de todo lo que incluye el programa.
#[tauri::command(async)]
fn licencias() -> Result<String, String> {
    let own = std::env::current_exe().map_err(|error| error.to_string())?;
    licenses(&own)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("No se pudo abrir ShareDesktop: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let places = places()?;
    // Se conserva hasta el final: soltarla permitiría abrir otra.
    let _only = match reserve(&places.settings) {
        Reservation::Taken => return say_already_open(),
        Reservation::Free(file) => file,
    };
    let shared = Shared(Arc::new(Mutex::new(Inner {
        app: App::new(places, look),
        pages: Vec::new(),
    })));
    let ticking = shared.clone();
    thread::Builder::new()
        .name("estado".into())
        .spawn(move || {
            loop {
                thread::sleep(TICK);
                let mut inner = ticking.lock();
                if inner.app.tick() {
                    let view = inner.app.view();
                    inner.pages.retain(|page| page.send(view.clone()).is_ok());
                }
            }
        })?;

    let closing = shared.clone();
    tauri::Builder::default()
        .manage(shared)
        .invoke_handler(tauri::generate_handler![conectar, pedir, foto, licencias])
        .setup(|app| {
            for window in &app.config().app.windows {
                WebviewWindowBuilder::from_config(app, window)?
                    .on_navigation(is_own_page)
                    .build()?;
            }
            Ok(())
        })
        .build(context())?
        .run(move |_, event| {
            // Sin bandeja no puede quedar nada compartiendo en segundo plano.
            if matches!(event, RunEvent::Exit) {
                closing.lock().app.close();
            }
        });
    Ok(())
}

/// La configuración y la página, incluidas en el programa.
fn context() -> Context {
    tauri::generate_context!()
}

/// Una ventana pequeña con el aviso, que se cierra sola. No toca los datos.
fn say_already_open() -> Result<(), Box<dyn Error>> {
    tauri::Builder::default()
        .setup(|app| {
            WebviewWindowBuilder::new(app, "repetida", WebviewUrl::App("repetida.html".into()))
                .title("ShareDesktop")
                .inner_size(460.0, 220.0)
                .resizable(false)
                .center()
                .on_navigation(is_own_page)
                .build()?;
            let handle = app.handle().clone();
            thread::Builder::new().name("aviso".into()).spawn(move || {
                thread::sleep(REPEATED_NOTICE);
                handle.exit(0);
            })?;
            Ok(())
        })
        .run(context())?;
    Ok(())
}

/// La página nunca sale de la que trae el programa.
fn is_own_page(url: &Url) -> bool {
    match url.scheme() {
        "tauri" => true,
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    }
}

/// El host y el receptor se instalan junto a la aplicación.
fn places() -> Result<Places, Box<dyn Error>> {
    let own = std::env::current_exe()?;
    let program =
        |name: &str| own.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    Ok(Places {
        host: program("sharedesktop-host"),
        receiver: program("sharedesktop-receiver"),
        settings: sharedesktop_settings::config_dir()?,
        data: sharedesktop_security::data_dir()?,
        env: Vec::new(),
        receiver_args: Vec::new(),
    })
}

/// Solo pregunta qué hay: no captura nada ni pide permiso.
fn look() -> Result<Offer, String> {
    // Un escritorio de Linux sin lo necesario no es un error que mostrar.
    let Ok(capture) = screen_capture(None) else {
        return Ok(Offer::default());
    };
    let kinds = capture.kinds().unwrap_or_default();
    let screens = capture.screens().map_err(|error| error.to_string())?;
    let screen = |screen: sharedesktop_video::Screen| Screen {
        number: screen.number,
        name: screen.name,
        size: screen.size,
        position: screen.position,
    };
    Ok(Offer {
        can_copy: kinds.contains(&Kind::Copy),
        can_extend: kinds.contains(&Kind::Extend),
        screens: screens.map(|screens| screens.into_iter().map(screen).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_pagina_no_puede_ir_a_otro_sitio() {
        let own = |url: &str| is_own_page(&url.parse().unwrap());
        assert!(own("tauri://localhost/index.html") && own("http://tauri.localhost/"));
        for other in [
            "https://ejemplo.invalid/",
            "http://tauri.localhost.ejemplo.invalid/",
            "file:///C:/x.html",
            "data:text/html,x",
        ] {
            assert!(!own(other), "{other}");
        }
    }
}
