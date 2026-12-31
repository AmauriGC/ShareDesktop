//! El host y el receptor reales, manejados por otro programa en 127.0.0.1.
//!
//! Usan el puerto normal, así que van de una en una y fallan si ya hay un host abierto.
//! El receptor se compila con `cargo test` de todo el proyecto, no con `-p`.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use sharedesktop_control::{Command, Event, Launch, Program, QualityChange, Status};

const LIMIT: Duration = Duration::from_secs(15);
const HELPER: &str = "SHAREDESKTOP_PRUEBA_CONTROL";

/// Todas usan el mismo puerto.
static PORT: Mutex<()> = Mutex::new(());

/// Carpeta de datos del host y del receptor, sin emparejar.
fn data(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("control")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    for name in ["host", "receptor"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
    }
    dir
}

fn host(dir: &Path) -> Launch {
    launch(
        PathBuf::from(env!("CARGO_BIN_EXE_sharedesktop-host")),
        &dir.join("host"),
    )
    .arg("--resolucion")
    .arg("640x360")
}

fn receiver(dir: &Path) -> Launch {
    let name = format!("sharedesktop-receiver{}", std::env::consts::EXE_SUFFIX);
    let path = Path::new(env!("CARGO_BIN_EXE_sharedesktop-host")).with_file_name(name);
    assert!(
        path.exists(),
        "falta el receptor: ejecuta cargo test sin -p"
    );
    launch(path, &dir.join("receptor"))
}

fn launch(path: PathBuf, data: &Path) -> Launch {
    Launch::new(path)
        .env("LOCALAPPDATA", data)
        .env("XDG_DATA_HOME", data)
}

/// Espera el evento que `pick` reconozca.
fn wait_for<T>(program: &Program, what: &str, pick: impl Fn(&Event) -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        match program.wait(Duration::from_millis(100)) {
            Ok(Some(event)) => {
                // Por la salida solo puede ir JSON.
                if let Event::Notice { mensaje } = &event {
                    assert!(!mensaje.contains("de control"), "{mensaje}");
                }
                if let Some(value) = pick(&event) {
                    return value;
                }
                seen.push(event);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    panic!("no llegó {what}; antes: {seen:#?}");
}

fn status(program: &Program) -> Status {
    wait_for(program, "un estado", |event| match event {
        Event::Status(status) => Some(status.clone()),
        _ => None,
    })
}

fn connected(program: &Program) -> String {
    wait_for(program, "la conexión", |event| match event {
        Event::Connected { nombre, .. } => Some(nombre.clone()),
        _ => None,
    })
}

/// Empareja a los dos y devuelve el host, que se queda compartiendo.
fn pair(dir: &Path) -> Program {
    let host = host(dir).arg("--emparejar").start().unwrap();
    let code = wait_for(&host, "el código", |event| match event {
        Event::Code { codigo, .. } => Some(codigo.clone()),
        _ => None,
    });
    let mut pairing = receiver(dir).arg("--emparejar").start().unwrap();
    wait_for(&pairing, "la petición del código", |event| {
        matches!(event, Event::CodeNeeded).then_some(())
    });
    pairing.send(&Command::Code { codigo: code }).unwrap();
    for program in [&pairing, &host] {
        wait_for(program, "el emparejamiento", |event| {
            matches!(event, Event::Paired { .. }).then_some(())
        });
    }
    wait_for(&host, "que el host esté listo", |event| {
        matches!(
            event,
            Event::Ready {
                ancho: Some(640),
                ..
            }
        )
        .then_some(())
    });
    host
}

#[test]
fn empareja_conecta_cambia_la_calidad_y_para() {
    let _port = PORT.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = data("completo");
    let mut host = pair(&dir);
    let mut receiver = receiver(&dir).arg("--sin-ventana").start().unwrap();
    assert!(!connected(&host).is_empty());
    assert!(!connected(&receiver).is_empty());
    let before = status(&host);
    assert!(before.retraso_ms.is_some() && !before.etapas.is_empty());
    status(&receiver);

    let change = QualityChange {
        mbps: Some(5),
        hz: Some(30),
        resolucion: Some("1280x720".into()),
    };
    host.send(&Command::Quality(change.clone())).unwrap();
    let rejected = wait_for(&host, "la respuesta", |event| match event {
        Event::Quality {
            mbps: Some(5),
            hz: Some(30),
            sin_aplicar,
        } => Some(sin_aplicar.clone()),
        _ => None,
    });
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].opcion, "resolucion");

    // En el receptor no depende de él, y lo dice.
    receiver.send(&Command::Quality(change)).unwrap();
    let rejected = wait_for(&receiver, "la negativa", |event| match event {
        Event::Quality { sin_aplicar, .. } => Some(sin_aplicar.len()),
        // El cambio no puede cortar la sesión.
        Event::End { motivo } => panic!("terminó: {motivo}"),
        _ => None,
    });
    assert_eq!(rejected, 3);
    // El primer segundo mezcla los dos ritmos.
    status(&receiver);
    status(&receiver);
    let after = status(&receiver);
    assert!(
        (20.0..35.0).contains(&after.cuadros_por_segundo),
        "{after:?}"
    );
    assert_eq!(after.errores, 0);

    let start = Instant::now();
    host.stop();
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    let told = wait_for(&receiver, "la despedida", |event| match event {
        Event::End { motivo } => Some(motivo.contains("dejó de compartir")),
        _ => None,
    });
    assert!(told);
    for name in ["desconectado", "fin"] {
        wait_for(&host, name, |event| match event {
            Event::Disconnected { .. } if name == "desconectado" => Some(()),
            Event::End { .. } if name == "fin" => Some(()),
            _ => None,
        });
    }
}

#[test]
fn el_receptor_para_y_el_host_sigue() {
    let _port = PORT.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = data("receptor");
    let mut host = pair(&dir);
    for _ in 0..2 {
        let mut receiver = receiver(&dir).arg("--sin-ventana").start().unwrap();
        connected(&host);
        connected(&receiver);
        receiver.stop();
        wait_for(&host, "la desconexión", |event| {
            matches!(event, Event::Disconnected { .. }).then_some(())
        });
        assert!(host.is_running());
        // Sin nadie conectado también se puede cambiar, para el siguiente.
        let change = QualityChange {
            mbps: Some(30),
            ..QualityChange::default()
        };
        host.send(&Command::Quality(change)).unwrap();
        wait_for(&host, "la respuesta", |event| {
            matches!(event, Event::Quality { mbps: Some(30), .. }).then_some(())
        });
    }
}

/// No es una prueba: es quien controla, en un proceso aparte que se puede matar.
#[test]
#[ignore = "la lanza `si_muere_quien_controla_terminan`"]
fn quien_controla() {
    let Some(dir) = std::env::var_os(HELPER).map(PathBuf::from) else {
        return;
    };
    let host = pair(&dir);
    let receiver = receiver(&dir).arg("--sin-ventana").start().unwrap();
    connected(&host);
    connected(&receiver);
    println!("\nPROCESOS {} {}", host.id(), receiver.id());
    // Si la prueba fallara, no queda abierto para siempre.
    thread::sleep(LIMIT * 2);
}

#[test]
fn si_muere_quien_controla_terminan() {
    let _port = PORT.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = data("huerfanos");
    let mut controller = Process::new(std::env::current_exe().unwrap())
        .args(["quien_controla", "--exact", "--ignored", "--nocapture"])
        .env(HELPER, &dir)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = BufReader::new(controller.stdout.take().unwrap());
    let ids: Vec<u32> = output
        .lines()
        .map_while(Result::ok)
        .find_map(|line| {
            let ids = line.strip_prefix("PROCESOS ")?;
            Some(ids.split(' ').map(|id| id.parse().unwrap()).collect())
        })
        .expect("no llegaron a conectarse");
    assert!(ids.iter().all(|&id| is_alive(id)));

    // Sin avisar a nadie, como si fallara o se cerrara a la fuerza.
    controller.kill().unwrap();
    controller.wait().unwrap();
    let start = Instant::now();
    while ids.iter().any(|&id| is_alive(id)) {
        assert!(start.elapsed() < Duration::from_secs(6), "siguen abiertos");
        thread::sleep(Duration::from_millis(100));
    }
    println!("terminaron en {:?}", start.elapsed());
}

fn is_alive(id: u32) -> bool {
    if cfg!(windows) {
        let output = Process::new("tasklist")
            .args(["/FI", &format!("PID eq {id}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        return String::from_utf8_lossy(&output.stdout).contains("sharedesktop-");
    }
    // Un proceso terminado puede seguir en la lista hasta que alguien lo recoja.
    std::fs::read_to_string(format!("/proc/{id}/stat")).is_ok_and(|stat| !stat.contains(") Z "))
}
