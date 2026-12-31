//! Lógica del receptor: se conecta al host, cuenta los cuadros y mide la latencia.

mod sequence;
mod stats;

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use sharedesktop_protocol::{DisplayMode, Message};
use sharedesktop_transport::{
    Connection, HANDSHAKE_TIMEOUT, Notice, TcpTransport, TransportError, client_handshake,
    latency_us, now_us,
};

use sequence::SequenceTracker;
use stats::{Total, Window};

pub use stats::Summary;

pub const HOST_ADDR: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 7420);

const REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// Todavía no hay ventana, así que se pide un modo fijo.
const REQUESTED_MODE: DisplayMode = DisplayMode {
    width: 1920,
    height: 1080,
    refresh_mhz: 60_000,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Tiempo antes de despedirse. Sin valor, sigue hasta que el host termine.
    pub duration: Option<Duration>,
}

/// Lo comparten el hilo que lee cuadros y el que muestra los datos.
type SharedWindow = Arc<Mutex<Window>>;

pub fn run(addr: SocketAddr, options: &Options) -> Result<Summary, TransportError> {
    let mut transport = TcpTransport::connect(addr, HANDSHAKE_TIMEOUT)?;
    let mode = client_handshake(
        &mut transport,
        "sharedesktop-receiver".into(),
        REQUESTED_MODE,
    )?;
    println!(
        "Conectado: {}x{} a {} mHz",
        mode.width, mode.height, mode.refresh_mhz
    );

    let window = SharedWindow::default();
    let start = Instant::now();
    let mut connection = {
        let window = Arc::clone(&window);
        let mut tracker = SequenceTracker::default();
        Connection::start(Box::new(transport), move |message| match message {
            Message::VideoFrame(frame) => {
                let latency = latency_us(frame.timestamp_us, now_us());
                let step = tracker.on_frame(frame.sequence, frame.keyframe);
                window
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .record(frame.data.len(), latency, &step);
                Ok(step.request_keyframe.then_some(Notice::Keyframe))
            }
            other => Err(TransportError::Unexpected(other.kind())),
        })?
    };

    let mut total = Total::default();
    let result = report_loop(
        &mut connection,
        &window,
        &mut total,
        start,
        options.duration,
    );
    let elapsed = start.elapsed();
    total.add(&take(&window));
    let reason = match result {
        Ok(Some(reason)) => reason,
        Ok(None) => {
            connection.finish("el receptor terminó")?;
            "tiempo cumplido".into()
        }
        Err(error) => connection.settle(error)?,
    };
    Ok(total.summary(elapsed, reason))
}

fn take(window: &SharedWindow) -> Window {
    std::mem::take(&mut *window.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Devuelve el motivo si el host se despide, o `None` al cumplirse el tiempo.
fn report_loop(
    connection: &mut Connection,
    window: &SharedWindow,
    total: &mut Total,
    start: Instant,
    duration: Option<Duration>,
) -> Result<Option<String>, TransportError> {
    let end = duration.map(|duration| start + duration);
    let mut last_report = start;
    loop {
        let next_report = last_report + REPORT_INTERVAL;
        let wake = end.map_or(next_report, |end| end.min(next_report));
        match connection.wait(wake.saturating_duration_since(Instant::now())) {
            None => {}
            Some(Notice::ReplyPong(timestamp_us)) => {
                connection.send(&Message::Pong { timestamp_us })?;
            }
            Some(Notice::Keyframe) => connection.send(&Message::RequestKeyframe)?,
            Some(Notice::Bye(reason)) => return Ok(Some(reason)),
            Some(Notice::Failed(error)) => return Err(error),
        }

        let now = Instant::now();
        if now >= next_report {
            let window = take(window);
            total.add(&window);
            println!("{}", window.report(now - last_report));
            last_report = now;
            connection.send(&Message::Ping {
                timestamp_us: now_us(),
            })?;
        }
        if end.is_some_and(|end| now >= end) {
            return Ok(None);
        }
    }
}
