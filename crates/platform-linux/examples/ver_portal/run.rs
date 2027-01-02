//! Permiso y sesión del portal.

use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, ResponseError, Session};
use ashpd::zbus::export::futures_core::Stream;

use crate::animation;
use crate::stream::{self, Case, Rate, Row, Shape};

type Failure = Box<dyn std::error::Error>;

/// Lo que se espera a que la persona responda el diálogo.
const DIALOG: Duration = Duration::from_secs(90);
/// Lo que se espera a cualquier otra respuesta del portal.
const REPLY: Duration = Duration::from_secs(10);

const USAGE: &str = "Uso: ver_portal [copiar|nueva] [fluidez] [--cursor-incluido]";

pub fn main() -> Result<(), Failure> {
    let mut shapes = vec![Shape::Copy, Shape::New];
    let mut cursor = CursorMode::METADATA;
    let mut fluid = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "copiar" => shapes = vec![Shape::Copy],
            "nueva" => shapes = vec![Shape::New],
            "fluidez" => fluid = true,
            // Uso interno: la ventana animada es este mismo programa.
            "--animar-copiar" => return animation::run(None),
            "--animar-nueva" => return animation::run(Some(stream::NEW_SIZE)),
            "--cursor-incluido" => cursor = CursorMode::EMBEDDED,
            _ => return Err(USAGE.into()),
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(check(&shapes, cursor, fluid))
}

async fn check(shapes: &[Shape], cursor: CursorMode, fluid: bool) -> Result<(), Failure> {
    let portal = within(REPLY, Screencast::new()).await??;
    let sources = within(REPLY, portal.available_source_types()).await??;
    let cursors = within(REPLY, portal.available_cursor_modes()).await??;
    println!(
        "Portal versión {}. Fuentes: {}. Modos de cursor: {}.",
        portal.version(),
        sources.bits(),
        cursors.bits()
    );
    if !cursors.contains(cursor) {
        return Err("El portal no ofrece ese modo de cursor.".into());
    }

    let sessions = sessions(shapes, cursor == CursorMode::METADATA, fluid);
    if fluid {
        println!(
            "Habrá {} diálogos y una animación. No pulses nada en ella.",
            sessions.len()
        );
    }
    let mut failed = false;
    let mut rows = Vec::new();
    for cases in &sessions {
        let Some(shape) = cases.first().map(|case| case.shape) else {
            continue;
        };
        println!("\n=== {} ===", shape.title());
        if !sources.contains(source(shape)) {
            println!("El portal no la ofrece.");
            failed = true;
            continue;
        }
        let session = within(REPLY, portal.create_session(Default::default())).await??;
        let result = watch(&portal, &session, cases, cursor, &mut rows).await;
        // Cerrarla quita el permiso, el diálogo si sigue abierto y la pantalla nueva.
        // Si GNOME ya la cerró, esto falla y da igual.
        let closed = within(REPLY, session.close()).await;
        if let Err(error) = result {
            println!("No se completó: {error}");
            failed = true;
        } else if matches!(closed, Ok(Ok(()))) {
            println!("Sesión cerrada.");
        }
    }
    if fluid {
        println!("\n{}", stream::comparison(&rows));
    }
    if failed {
        return Err("Algo no se pudo comprobar.".into());
    }
    Ok(())
}

/// Lo que se prueba con cada permiso.
fn sessions(shapes: &[Shape], metadata: bool, fluid: bool) -> Vec<Vec<Case>> {
    let mut sessions = Vec::new();
    for &shape in shapes {
        let case = |rate| Case {
            shape,
            rate,
            metadata,
            fluid,
        };
        match (fluid, shape) {
            (false, _) => sessions.push(vec![case(Rate::Sixty)]),
            (true, Shape::Copy) => sessions.push(Rate::ALL.map(case).to_vec()),
            // GNOME fija la frecuencia al crear la pantalla: cada límite necesita otra.
            (true, Shape::New) => sessions.extend(Rate::ALL.map(|rate| vec![case(rate)])),
        }
    }
    sessions
}

async fn watch(
    portal: &Screencast,
    session: &Session<Screencast>,
    cases: &[Case],
    cursor: CursorMode,
    rows: &mut Vec<Row>,
) -> Result<(), Failure> {
    let shape = cases.first().ok_or("no hay nada que probar")?.shape;
    let options = SelectSourcesOptions::default()
        .set_sources(source(shape))
        .set_cursor_mode(cursor)
        .set_multiple(false)
        .set_persist_mode(PersistMode::DoNot);
    within(REPLY, portal.select_sources(session, options))
        .await??
        .response()?;
    let closed = within(REPLY, session.receive_closed()).await??;

    println!("Responde el diálogo del sistema ({} s).", DIALOG.as_secs());
    let answer = within(DIALOG, portal.start(session, None, Default::default())).await??;
    let streams = match answer.response() {
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => {
            return Err("se canceló el diálogo".into());
        }
        other => other?,
    };
    let chosen = streams.streams().first().ok_or("el portal no dio nada")?;
    println!(
        "Permiso dado. El portal dice: tamaño {:?}, posición {:?}.",
        chosen.size(),
        chosen.position()
    );
    let node = chosen.pipe_wire_node_id();
    let stop = Arc::new(AtomicBool::new(false));
    let mut closed = pin!(closed);
    for &case in cases {
        let remote = within(
            REPLY,
            portal.open_pipe_wire_remote(session, Default::default()),
        )
        .await??;
        // PipeWire tiene su propio bucle: va en otro hilo y siempre termina solo.
        let worker = tokio::task::spawn_blocking({
            let stop = stop.clone();
            move || stream::watch(remote, node, case, &stop)
        });
        let mut worker = pin!(worker);
        let report = poll_fn(|context| {
            if !stop.load(Ordering::Relaxed) && closed.as_mut().poll_next(context).is_ready() {
                println!("El portal avisó de que la sesión se cerró.");
                stop.store(true, Ordering::Relaxed);
            }
            worker.as_mut().poll(context)
        })
        .await??;
        println!("{}", report.text);
        rows.extend(report.rows);
        if stop.load(Ordering::Relaxed) {
            return Err("la sesión se cerró antes de tiempo".into());
        }
    }
    Ok(())
}

fn source(shape: Shape) -> SourceType {
    match shape {
        Shape::Copy => SourceType::MONITOR,
        Shape::New => SourceType::VIRTUAL,
    }
}

async fn within<F: Future>(limit: Duration, future: F) -> Result<F::Output, String> {
    tokio::time::timeout(limit, future)
        .await
        .map_err(|_| format!("sin respuesta en {} s", limit.as_secs()))
}
