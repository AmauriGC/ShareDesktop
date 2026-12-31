//! El receptor real, manejado por otro programa. Sin host y sin abrir ventanas.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use sharedesktop_control::{Command, Event, Launch, PairingCode, Program, QualityChange};

const LIMIT: Duration = Duration::from_secs(10);

/// Con identidad y datos propios.
fn launch(test: &str) -> Launch {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("control")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Launch::new(env!("CARGO_BIN_EXE_sharedesktop-receiver"))
        .env("LOCALAPPDATA", &dir)
        .env("XDG_DATA_HOME", &dir)
}

/// Todos los eventos hasta que termina.
fn rest(program: &Program) -> Vec<Event> {
    let mut events = Vec::new();
    while let Ok(event) = program.wait(LIMIT) {
        events.push(event.expect("el programa no terminó a tiempo"));
    }
    events
}

#[test]
fn un_error_en_las_opciones_sale_como_evento() {
    let events = rest(&launch("opciones").arg("--otra").start().unwrap());
    assert!(
        matches!(&events[..], [Event::Error { mensaje }, Event::End { .. }]
        if mensaje.contains("--otra"))
    );
}

#[test]
fn pide_el_codigo_y_termina_si_quien_controla_se_va() {
    let mut program = launch("codigo").arg("--emparejar").start().unwrap();
    assert_eq!(program.wait(LIMIT), Ok(Some(Event::CodeNeeded)));
    // Un código imposible se explica, sin repetirlo, y se vuelve a pedir.
    let bad = PairingCode::new("12x4");
    program.send(&Command::Code { codigo: bad }).unwrap();
    let Ok(Some(Event::Notice { mensaje })) = program.wait(LIMIT) else {
        panic!("faltó el aviso");
    };
    assert!(!mensaje.contains("12x4"), "{mensaje}");
    assert_eq!(program.wait(LIMIT), Ok(Some(Event::CodeNeeded)));
    program
        .send(&Command::Quality(QualityChange::default()))
        .unwrap();

    let start = Instant::now();
    program.stop();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!program.is_running());
    assert!(matches!(&rest(&program)[..], [Event::End { .. }]));
}
