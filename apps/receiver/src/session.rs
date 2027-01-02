use std::{
    net::SocketAddr,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use sharedesktop_control::{Event, NotApplied, QualityChange};
use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_security::{Permission, Store, computer_name};
use sharedesktop_transport::{
    Accepted, Connection, Notice, TransportError, client_handshake, now_us,
};
use sharedesktop_video::VideoError;

use crate::{
    Options,
    connect::connect,
    decode::{Output, VideoPipeline},
    done::Confirmations,
    stats::{SharedWindow, Summary, Total},
};

const REPORT_INTERVAL: Duration = Duration::from_secs(1);
/// Tiempo máximo que tarda en notarse que se cerró la ventana.
const STOP_INTERVAL: Duration = Duration::from_millis(50);

/// Lo que se dice de la pantalla propia si no se sabe.
pub const UNKNOWN_SCREEN: DisplayMode = DisplayMode {
    width: 1920,
    height: 1080,
    refresh_mhz: 60_000,
};

/// Lo que la ventana necesita saber al empezar.
#[derive(Debug, Clone)]
pub struct Session {
    /// Nombre del host. Lo eligió él: solo sirve para mostrarlo.
    pub name: String,
    pub is_test_image: bool,
    pub mode: DisplayMode,
    /// El host es este mismo equipo y podría estar capturando la ventana.
    pub same_computer: bool,
}

/// Conexión completa con el host. `screen` es la pantalla de aquí: una pantalla nueva del
/// host toma su tamaño, y las demás solo respetan su frecuencia. Termina al cumplirse el tiempo, cuando `stop`
/// es verdadero o cuando el host se despide.
pub fn run_session(
    addr: SocketAddr,
    store: &Store,
    options: &Options,
    screen: DisplayMode,
    stats: &SharedWindow,
    stop: &AtomicBool,
    make_output: impl FnOnce(Session, &Confirmations) -> Option<Output>,
) -> Result<Summary, TransportError> {
    let mut transport = connect(addr, store)?;
    let same_computer = addr.ip().to_canonical().is_loopback()
        || transport.peer() == store.identity().fingerprint();
    let Accepted {
        mode,
        is_test_image,
    } = client_handshake(&mut transport, computer_name(), screen)?;
    options.reporter.console(&format!(
        "Conectado: {}x{} a {} mHz",
        mode.width, mode.height, mode.refresh_mhz
    ));
    let name = store
        .find(transport.peer(), Permission::WeCanView)
        .ok()
        .flatten()
        .map_or_else(String::new, |peer| peer.name);
    options.reporter.event(Event::Connected {
        nombre: name.clone(),
        huella: transport.peer().to_hex(),
        ancho: mode.width.into(),
        alto: mode.height.into(),
        hz: mode.refresh_mhz / 1000,
    });

    // Windows oculta esta ventana de la captura. En Linux no se puede.
    if same_computer && !is_test_image && cfg!(target_os = "linux") {
        options.reporter.say(
            "Este equipo está viendo su propia pantalla: si la ventana está en ella, se verá \
             repetida dentro de sí misma",
        );
    }

    let size = (mode.width.into(), mode.height.into());
    let confirmations = Confirmations::default();
    let session = Session {
        name,
        is_test_image,
        mode,
        same_computer,
    };
    let output = make_output(session, &confirmations);
    let mut pipeline =
        VideoPipeline::new(size, stats.clone(), output, confirmations.clone()).map_err(internal)?;
    let start = Instant::now();
    let mut connection = Connection::start(Box::new(transport), move |message| match message {
        Message::VideoFrame(frame) => {
            let request_keyframe = pipeline.on_frame(&frame).map_err(internal)?;
            Ok(request_keyframe.then_some(Notice::Keyframe))
        }
        other => Err(TransportError::Unexpected(other.kind())),
    })?;
    confirmations.set_waker(connection.waker());

    let mut total = Total::default();
    let result = report_loop(
        &mut connection,
        options,
        &confirmations,
        stats,
        &mut total,
        start,
        stop,
    );
    let elapsed = start.elapsed();
    total.add(&stats.take());
    let reason = match result {
        Ok(End::Host(reason)) => reason,
        Ok(End::Receiver(reason)) => {
            connection.finish("el receptor terminó")?;
            reason.into()
        }
        Err(error) => connection.settle(error)?,
    };
    Ok(total.summary(elapsed, reason))
}

fn internal(error: VideoError) -> TransportError {
    TransportError::Internal(error.to_string())
}

/// De aquí no depende la calidad.
fn refuse(change: &QualityChange) -> Event {
    let asked = [
        ("mbps", change.mbps.is_some()),
        ("hz", change.hz.is_some()),
        ("resolucion", change.resolucion.is_some()),
    ];
    Event::Quality {
        mbps: None,
        hz: None,
        sin_aplicar: asked
            .into_iter()
            .filter(|(_, asked)| *asked)
            .map(|(option, _)| NotApplied {
                opcion: option.into(),
                motivo: "la decide el equipo que comparte".into(),
            })
            .collect(),
    }
}

enum End {
    Host(String),
    Receiver(&'static str),
}

fn report_loop(
    connection: &mut Connection,
    options: &Options,
    confirmations: &Confirmations,
    stats: &SharedWindow,
    total: &mut Total,
    start: Instant,
    stop: &AtomicBool,
) -> Result<End, TransportError> {
    let end = options.duration.map(|duration| start + duration);
    let mut last_report = start;
    loop {
        let next_report = last_report + REPORT_INTERVAL;
        let wake = end.map_or(next_report, |end| end.min(next_report));
        let timeout = wake.saturating_duration_since(Instant::now());
        match connection.wait(timeout.min(STOP_INTERVAL)) {
            // Las confirmaciones se envían abajo.
            None | Some(Notice::Wake | Notice::FrameDone(..)) => {}
            Some(Notice::ReplyPong(timestamp_us)) => {
                connection.send(&Message::Pong { timestamp_us })?;
            }
            Some(Notice::Keyframe) => connection.send(&Message::RequestKeyframe)?,
            Some(Notice::Bye(reason)) => return Ok(End::Host(reason)),
            Some(Notice::Failed(error)) => return Err(error),
        }

        let now = Instant::now();
        for done in confirmations.take(now) {
            connection.send(&Message::FrameDone(done))?;
        }
        if now >= next_report {
            let mut window = stats.take();
            total.add(&window);
            let elapsed = now - last_report;
            if options.reporter.is_control() {
                let status = window.status(elapsed, total);
                options.reporter.event(Event::Status(status));
            } else {
                options.reporter.console(&window.report(elapsed));
            }
            last_report = now;
            connection.send(&Message::Ping {
                timestamp_us: now_us(),
            })?;
        }
        if let Some(change) = options.controls.take_quality() {
            options.reporter.event(refuse(&change));
        }
        if options.controls.is_stopped() {
            return Ok(End::Receiver("lo pidió quien controla el programa"));
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(End::Receiver("ventana cerrada"));
        }
        if end.is_some_and(|end| now >= end) {
            return Ok(End::Receiver("tiempo cumplido"));
        }
    }
}
