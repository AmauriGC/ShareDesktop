//! Lo que se puede hacer con la interfaz, sin dibujarla y con los programas reales en
//! 127.0.0.1. Usa el puerto normal: falla si ya hay un host abierto.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sharedesktop::{App, Offer, Places, Screen};
use sharedesktop_security::Capture;

const LIMIT: Duration = Duration::from_secs(20);

/// Todas usan el mismo puerto.
static PORT: Mutex<()> = Mutex::new(());

fn app(test: &str) -> App {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("aplicacion")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    open(&dir)
}

fn open(dir: &Path) -> App {
    let program = |name: &str| {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let path = PathBuf::from(env!("CARGO_BIN_EXE_sharedesktop")).with_file_name(name);
        assert!(
            path.exists(),
            "faltan los programas: ejecuta cargo test sin -p"
        );
        path
    };
    let name = if cfg!(windows) {
        "ShareDesktop"
    } else {
        "sharedesktop"
    };
    let screens = || {
        Ok(Offer {
            can_copy: true,
            can_extend: false,
            screens: Some(vec![Screen {
                number: 1,
                name: "Pantalla".into(),
                size: (1920, 1080),
                position: (0, 0),
            }]),
        })
    };
    App::new(
        Places {
            host: program("sharedesktop-host"),
            receiver: program("sharedesktop-receiver"),
            settings: dir.join("config"),
            data: dir.join(name),
            env: ["LOCALAPPDATA", "XDG_DATA_HOME"]
                .map(|name| (name.into(), dir.into()))
                .into(),
            receiver_args: vec!["--sin-ventana".into()],
        },
        screens,
    )
}

/// Igual que la página: el texto JSON pasa por la misma validación.
fn ask(app: &mut App, request: Value) -> Result<(), String> {
    app.request(serde_json::from_value(request).unwrap())
}

fn wait_for(app: &mut App, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        app.tick();
        let view = app.view();
        if ready(&view) {
            return view;
        }
        assert!(start.elapsed() < LIMIT, "no llegó {what}: {view:#}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// Comparte la imagen de prueba y se conecta a sí mismo.
fn connect(app: &mut App) -> Value {
    let share = json!({"pide": "compartir", "pantalla": null, "red": false, "emparejar": true});
    ask(app, share).unwrap();
    let view = wait_for(app, "el código", |view| {
        view["compartiendo"]["codigo"].is_object()
    });
    let code = view["compartiendo"]["codigo"]["texto"].clone();
    let address = view["compartiendo"]["direccion"].clone();
    ask(app, json!({"pide": "emparejar", "direccion": address})).unwrap();
    wait_for(app, "la petición del código", |view| {
        view["viendo"]["falta_codigo"] == true
    });
    ask(app, json!({"pide": "codigo", "codigo": code})).unwrap();
    // Al emparejarse se conecta solo.
    wait_for(app, "el estado de los dos", |view| {
        view["compartiendo"]["estado"]["retraso_ms"].is_number()
            && view["viendo"]["estado"]["retraso_ms"].is_number()
    })
}

#[test]
fn empareja_comparte_ve_cambia_la_calidad_y_detiene() {
    let _port = PORT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut app = app("completo");
    let view = connect(&mut app);
    let peer = &view["equipos"][0];
    assert_eq!(view["viendo"]["nombre"], peer["nombre"]);
    assert_eq!(
        (&peer["me_ve"], &peer["lo_veo"]),
        (&json!(true), &json!(true))
    );
    let fingerprint = peer["huella"].clone();
    // Con qué se comprime depende del equipo, pero siempre se dice.
    let encoder = &view["compartiendo"]["codificador"];
    assert!(encoder["nombre"].is_string(), "{view:#}");
    if encoder["gpu"] == false {
        assert!(encoder["motivo"].is_string(), "{encoder}");
    }

    // El equipo conectado tiene lo suyo; los demás siguen igual.
    ask(
        &mut app,
        json!({"pide": "imagen", "equipo": fingerprint, "hz": 30}),
    )
    .unwrap();
    let view = wait_for(&mut app, "los 30 Hz", |view| {
        view["compartiendo"]["equipo"]["hz"] == 30
    });
    assert_eq!(view["imagen"]["hz"], 60);
    assert_eq!(view["equipos"][0]["imagen"]["hz"], 30);
    ask(
        &mut app,
        json!({"pide": "imagen_como_todos", "equipo": fingerprint}),
    )
    .unwrap();
    wait_for(&mut app, "los 60 Hz", |view| {
        view["compartiendo"]["equipo"]["hz"] == 60 && !view["viendo"].is_null()
    });

    // Dejar de ver no deja de compartir, y se puede volver sin otro código.
    ask(&mut app, json!({"pide": "detener_ver"})).unwrap();
    wait_for(&mut app, "la desconexión", |view| {
        view["compartiendo"]["equipo"].is_null()
    });
    ask(&mut app, json!({"pide": "ver", "huella": fingerprint})).unwrap();
    let peers = app.view()["equipos"].clone();
    assert_eq!(app.view()["viendo"]["nombre"], peers[0]["nombre"]);
    wait_for(&mut app, "la segunda conexión", |view| {
        view["compartiendo"]["equipo"].is_object() && view["viendo"]["equipo"].is_object()
    });

    ask(&mut app, json!({"pide": "detener_compartir"})).unwrap();
    let view = wait_for(&mut app, "el final", |view| view["viendo"].is_null());
    assert!(view["compartiendo"].is_null());

    // Sin la GPU ni se intenta, y no hay nada que explicar.
    ask(&mut app, json!({"pide": "gpu", "activa": false})).unwrap();
    let share = json!({"pide": "compartir", "pantalla": null, "red": false, "emparejar": false});
    ask(&mut app, share).unwrap();
    wait_for(&mut app, "que escuche", |view| {
        view["compartiendo"]["direccion"].is_string()
    });
    ask(&mut app, json!({"pide": "ver", "huella": fingerprint})).unwrap();
    let view = wait_for(&mut app, "el codificador", |view| {
        view["compartiendo"]["codificador"].is_object()
    });
    let expected = json!({"nombre": "OpenH264 (procesador)", "gpu": false, "motivo": null});
    assert_eq!(view["compartiendo"]["codificador"], expected);
    ask(&mut app, json!({"pide": "detener_compartir"})).unwrap();
    wait_for(&mut app, "el segundo final", |view| {
        view["viendo"].is_null()
    });

    ask(&mut app, json!({"pide": "olvidar", "huella": fingerprint})).unwrap();
    assert_eq!(app.view()["equipos"], json!([]));
}

#[test]
fn un_codigo_equivocado_se_explica_y_cerrar_lo_detiene_todo() {
    let _port = PORT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut app = app("equivocado");
    let share = json!({"pide": "compartir", "pantalla": null, "red": false, "emparejar": false});
    ask(&mut app, share.clone()).unwrap();
    // Sin equipos conocidos, compartir empieza por emparejar.
    let view = wait_for(&mut app, "el código", |view| {
        view["compartiendo"]["codigo"].is_object()
    });
    let good = view["compartiendo"]["codigo"]["texto"].as_str().unwrap();
    let wrong = if good.contains('1') {
        "222222"
    } else {
        "111111"
    };
    assert!(
        ask(&mut app, share)
            .unwrap_err()
            .contains("ya se está compartiendo")
    );

    ask(
        &mut app,
        json!({"pide": "emparejar", "direccion": "127.0.0.1"}),
    )
    .unwrap();
    wait_for(&mut app, "la petición", |view| {
        view["viendo"]["falta_codigo"] == true
    });
    ask(&mut app, json!({"pide": "codigo", "codigo": wrong})).unwrap();
    let view = wait_for(&mut app, "el error", |view| view["viendo"].is_null());
    let messages = view["avisos"].to_string();
    assert!(messages.contains("no coincide"), "{messages}");
    assert!(!messages.contains("--"), "{messages}");

    app.close();
    // El puerto queda libre: el host ya no está.
    std::net::TcpListener::bind("127.0.0.1:7420").unwrap();
}

#[test]
fn la_apariencia_se_conserva_y_lo_absurdo_se_rechaza() {
    let mut first = app("apariencia");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("aplicacion/apariencia");
    ask(&mut first, json!({"pide": "base", "base": "bosque"})).unwrap();
    for (key, value) in [
        ("texto.tamano", json!(20)),
        ("texto.letra", json!("Space Grotesk")),
        ("forma.lado", json!("derecha")),
        ("color.principal", json!("#ff0000")),
    ] {
        ask(
            &mut first,
            json!({"pide": "tema", "clave": key, "valor": value}),
        )
        .unwrap();
    }
    ask(
        &mut first,
        json!({"pide": "pantalla_completa", "activa": true}),
    )
    .unwrap();
    let exported = first.view()["tema_texto"].clone();
    first.close();

    let mut second = open(&dir);
    let view = second.view();
    assert_eq!(view["tema"]["base"], "bosque");
    assert_eq!(view["tema"]["size"], 20);
    assert_eq!(view["tema"]["colors"]["accent"], "#ff0000");
    assert_eq!(view["pantalla_completa"], true);

    ask(&mut second, json!({"pide": "restablecer_tema"})).unwrap();
    assert_eq!(second.view()["tema"]["base"], "mono");
    ask(&mut second, json!({"pide": "importar", "texto": exported})).unwrap();
    assert_eq!(second.view()["tema"]["size"], 20);

    let before = second.view()["tema"].clone();
    for bad in [
        json!({"pide": "importar", "texto": "<script>alert(1)</script>"}),
        json!({"pide": "tema", "clave": "texto.letra", "valor": "<b>x</b>"}),
        json!({"pide": "tema", "clave": "texto.tamano", "valor": 900}),
        json!({"pide": "base", "base": "otro"}),
        json!({"pide": "imagen", "mbps": 900}),
        json!({"pide": "funcion", "id": "audio", "activa": true}),
        json!({"pide": "foto", "datos": "data:text/html,x"}),
        json!({"pide": "emparejar", "direccion": "8.8.8.8"}),
        json!({"pide": "ver", "huella": "no existe"}),
    ] {
        assert!(ask(&mut second, bad.clone()).is_err(), "{bad}");
    }
    assert_eq!(second.view()["tema"], before);
}

#[test]
fn el_permiso_de_captura_solo_se_recuerda_si_se_pide_y_se_olvida_al_apagarlo() {
    let mut app = app("permiso");
    let store = sharedesktop_security::Store::open(
        Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("aplicacion/permiso")
            .join(if cfg!(windows) {
                "ShareDesktop"
            } else {
                "sharedesktop"
            }),
    )
    .unwrap();
    let permission = |app: &App| app.view()["permiso"].clone();
    assert_eq!(
        permission(&app),
        json!({"recordar": false, "guardado": false, "guardado_nueva": false})
    );
    ask(
        &mut app,
        json!({"pide": "recordar_permiso", "activa": true}),
    )
    .unwrap();
    store
        .save_capture_permission(Capture::Copy, "secreto")
        .unwrap();
    assert_eq!(
        permission(&app),
        json!({"recordar": true, "guardado": true, "guardado_nueva": false})
    );
    // La página solo sabe que existe.
    assert!(!app.view().to_string().contains("secreto"));
    ask(&mut app, json!({"pide": "olvidar_permiso"})).unwrap();
    assert_eq!(
        permission(&app),
        json!({"recordar": true, "guardado": false, "guardado_nueva": false})
    );
    store
        .save_capture_permission(Capture::Copy, "secreto")
        .unwrap();
    ask(
        &mut app,
        json!({"pide": "recordar_permiso", "activa": false}),
    )
    .unwrap();
    assert!(!store.has_capture_permission(Capture::Copy));
}
