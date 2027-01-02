//! Flujo de PipeWire: negocia el formato y cuenta lo que llega, sin leer los píxeles.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::Write;
use std::io::Cursor;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pipewire::buffer::Buffer;
use pipewire::context::ContextRc;
use pipewire::keys;
use pipewire::loop_::Timeout;
use pipewire::main_loop::MainLoopRc;
use pipewire::properties::properties;
use pipewire::spa::buffer::meta::MetaCursor;
use pipewire::spa::buffer::{ChunkFlags, DataType};
use pipewire::spa::param::ParamType;
use pipewire::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use pipewire::spa::param::video::{VideoFormat, VideoInfoRaw};
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{ChoiceValue, Object, Pod, Property, Value, object, property};
use pipewire::spa::sys;
use pipewire::spa::utils::{
    Choice, ChoiceEnum, ChoiceFlags, Direction, Fraction, Id, Rectangle, SpaTypes,
};
use pipewire::stream::{StreamBox, StreamFlags, StreamState};

use crate::animation::Animation;

/// Tamaño que se pide para la pantalla nueva. Es distinto del habitual a propósito:
/// así se ve si GNOME lo respeta o usa el suyo.
pub const NEW_SIZE: Rectangle = Rectangle {
    width: 1600,
    height: 900,
};
/// Lo que se espera a que empiece la imagen.
const START: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Copy,
    New,
}

impl Shape {
    pub fn title(self) -> &'static str {
        match self {
            Self::Copy => "Copiar una pantalla",
            Self::New => "Pantalla nueva",
        }
    }
}

/// Límite de frecuencia que se pide con `maxFramerate`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rate {
    Sixty,
    Higher,
    /// Sin mencionarlo. No se pide 0/1: GNOME crearía una pantalla nueva de 0 Hz.
    Unset,
}

impl Rate {
    pub const ALL: [Self; 3] = [Self::Sixty, Self::Higher, Self::Unset];

    fn title(self) -> &'static str {
        match self {
            Self::Sixty => "60/1",
            Self::Higher => "120/1",
            Self::Unset => "sin límite",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Case {
    pub shape: Shape,
    pub rate: Rate,
    /// El cursor viene aparte.
    pub metadata: bool,
    /// Con la ventana animada.
    pub fluid: bool,
}

struct Step {
    seconds: u64,
    name: &'static str,
    instruction: &'static str,
    /// Termina en cuanto llega el cursor.
    until_cursor: bool,
}

const fn step(seconds: u64, name: &'static str, instruction: &'static str) -> Step {
    Step {
        seconds,
        name,
        instruction,
        until_cursor: false,
    }
}

impl Case {
    fn steps(self) -> &'static [Step] {
        const STILL: Step = step(5, "ratón quieto", "Suelta el ratón.");
        match (self.fluid, self.shape) {
            (false, Shape::Copy) => {
                &const {
                    [
                        step(6, "quieto", "No toques nada."),
                        step(
                            8,
                            "solo ratón",
                            "Mueve SOLO el ratón, sin parar, sobre el escritorio vacío.",
                        ),
                        step(8, "ventana", "Arrastra una ventana sin parar."),
                    ]
                }
            }
            (false, Shape::New) => {
                &const {
                    [
                        step(
                            12,
                            "preparar",
                            "Lleva el ratón a la pantalla nueva, normalmente a la derecha, y déjalo ahí.",
                        ),
                        step(6, "quieto", "No toques nada."),
                        step(
                            8,
                            "solo ratón",
                            "Mueve SOLO el ratón, sin parar, dentro de la pantalla nueva.",
                        ),
                        step(
                            15,
                            "ventana",
                            "Arrastra una ventana a la pantalla nueva y muévela dentro.",
                        ),
                    ]
                }
            }
            (true, Shape::Copy) => {
                &const {
                    [
                        STILL,
                        step(
                            6,
                            "con ratón",
                            "Mueve el ratón sin parar, sin arrastrar nada.",
                        ),
                    ]
                }
            }
            (true, Shape::New) => {
                &const {
                    [
                        STILL,
                        Step {
                            seconds: 20,
                            name: "entrar",
                            instruction: "Lleva el ratón a la pantalla nueva, normalmente a la derecha.",
                            until_cursor: true,
                        },
                        step(
                            6,
                            "con ratón",
                            "¡Dentro! Mueve el ratón sin parar y sin salir de ella.",
                        ),
                    ]
                }
            }
        }
    }
}

/// Resultado de un paso con la animación, para comparar.
pub struct Row {
    shape: Shape,
    rate: Rate,
    negotiated: String,
    /// Con el cursor incluido no se informan posiciones.
    metadata: bool,
    step: &'static str,
    images: f64,
    notices: f64,
    animation: f64,
    pause: Duration,
    positions: usize,
}

pub struct Report {
    pub text: String,
    pub rows: Vec<Row>,
}

/// Un paso terminado.
struct Done {
    name: &'static str,
    time: Duration,
    tally: Tally,
    /// Cuadros que dibujó la animación.
    drawn: u32,
}

/// Lo que llegó en un paso.
#[derive(Default)]
struct Tally {
    images: u32,
    /// Búferes sin imagen: solo traen el cursor.
    empty: u32,
    /// Búferes cuyo tamaño o paso entre filas no cuadra con el formato.
    wrong: u32,
    positions: HashSet<(i32, i32)>,
    /// Veces que llegó el dibujo del cursor.
    drawings: u32,
    last_image: Option<Instant>,
    /// Lo más que pasó entre dos imágenes.
    pause: Duration,
}

#[derive(Default)]
struct Record {
    format: Option<VideoInfoRaw>,
    formats: Vec<String>,
    memory: Option<(DataType, i32)>,
    states: Vec<String>,
    ended: Option<String>,
    tally: Tally,
}

impl Record {
    fn add(&mut self, buffer: &mut Buffer<'_>) {
        if let Some(cursor) = buffer.find_meta::<MetaCursor>()
            && cursor.is_valid()
        {
            let position = cursor.position();
            self.tally.positions.insert((position.x, position.y));
            if cursor.bitmap_offset() != 0 {
                self.tally.drawings += 1;
            }
        }
        let Some(data) = buffer.datas_mut().first() else {
            self.tally.wrong += 1;
            return;
        };
        if data.as_raw().chunk.is_null() {
            self.tally.wrong += 1;
            return;
        }
        let chunk = data.chunk();
        if chunk.size() == 0 || chunk.flags().contains(ChunkFlags::CORRUPTED) {
            self.tally.empty += 1;
            return;
        }
        self.memory = Some((data.type_(), chunk.stride()));
        let size = self
            .format
            .map(|format| format.size())
            .unwrap_or(Rectangle {
                width: 0,
                height: 0,
            });
        let stride = u64::try_from(chunk.stride()).unwrap_or(0);
        let needed = stride * u64::from(size.height);
        let available = u64::from(data.as_raw().maxsize);
        if size.width == 0
            || stride < u64::from(size.width) * 4
            || u64::from(chunk.offset()) + needed > available
        {
            self.tally.wrong += 1;
        } else {
            self.tally.images += 1;
            let now = Instant::now();
            if let Some(last) = self.tally.last_image.replace(now) {
                self.tally.pause = self.tally.pause.max(now - last);
            }
        }
    }
}

/// Mira el flujo paso a paso y devuelve el resumen. Siempre termina sola.
pub fn watch(remote: OwnedFd, node: u32, case: Case, stop: &AtomicBool) -> Result<Report, String> {
    run(remote, node, case, stop).map_err(|error| error.to_string())
}

fn run(
    remote: OwnedFd,
    node: u32,
    case: Case,
    stop: &AtomicBool,
) -> Result<Report, Box<dyn std::error::Error>> {
    pipewire::init();
    let main_loop = MainLoopRc::new(None)?;
    let context = ContextRc::new(&main_loop, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    let stream = StreamBox::new(
        &core,
        "sharedesktop-ver-portal",
        properties! {
            *keys::MEDIA_TYPE => "Video",
            *keys::MEDIA_CATEGORY => "Capture",
            *keys::MEDIA_ROLE => "Screen",
        },
    )?;
    let replies = [serialize(buffers())?, serialize(cursor_meta())?];
    let record = Rc::new(RefCell::new(Record::default()));
    let _listener = stream
        .add_local_listener_with_user_data(record.clone())
        .state_changed(|_, record, _, new| {
            let mut record = record.borrow_mut();
            // `Unconnected` y `Error` no tienen vuelta atrás.
            match &new {
                StreamState::Error(error) => record.ended = Some(error.clone()),
                StreamState::Unconnected => record.ended = Some("se desconectó".into()),
                _ => {}
            }
            record.states.push(format!("{new:?}"));
        })
        .param_changed(move |stream, record, id, param| {
            let Some(param) = param.filter(|_| id == ParamType::Format.as_raw()) else {
                return;
            };
            let mut format = VideoInfoRaw::new();
            if format.parse(param).is_err() {
                record.borrow_mut().ended = Some("formato ilegible".into());
                return;
            }
            {
                let mut record = record.borrow_mut();
                record.format = Some(format);
                record.formats.push(describe(&format));
            }
            let mut params: Vec<&Pod> = replies.iter().filter_map(|b| Pod::from_bytes(b)).collect();
            if let Err(error) = stream.update_params(&mut params) {
                record.borrow_mut().ended = Some(error.to_string());
            }
        })
        .process(|stream, record| {
            while let Some(mut buffer) = stream.dequeue_buffer() {
                record.borrow_mut().add(&mut buffer);
            }
        })
        .register()?;

    let offer = serialize(formats(case.shape, case.rate))?;
    let mut params = [Pod::from_bytes(&offer).ok_or("formato mal construido")?];
    // Sin MAP_BUFFERS: los píxeles ni siquiera se abren.
    stream.connect(
        Direction::Input,
        Some(node),
        StreamFlags::AUTOCONNECT | StreamFlags::DONT_RECONNECT,
        &mut params,
    )?;

    let ended = || stop.load(Ordering::Relaxed) || record.borrow().ended.is_some();
    let turn = || {
        main_loop
            .loop_()
            .iterate(Timeout::Finite(Duration::from_millis(50)))
    };
    let begin = Instant::now();
    while stream.state() != StreamState::Streaming && !ended() {
        if begin.elapsed() > START {
            let states = record.borrow().states.join(" -> ");
            return Err(format!("la imagen no empezó. Estados: {states}").into());
        }
        turn();
    }

    if case.fluid {
        println!("Límite pedido: {}.", case.rate.title());
    }
    let animation = match case.fluid {
        true => Some(Animation::start(case.shape)?),
        false => None,
    };
    let drawn = || animation.as_ref().map_or(0, Animation::drawn);
    if animation.is_some() {
        let begin = Instant::now();
        while drawn() == 0 && !ended() {
            if begin.elapsed() > START {
                return Err("la animación no empezó".into());
            }
            turn();
        }
        // GNOME anima la ventana al abrirla: eso no se mide.
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(1) && !ended() {
            turn();
        }
        record.borrow_mut().tally = Tally::default();
    }

    let mut results = Vec::new();
    for step in case.steps() {
        if ended() {
            break;
        }
        println!("[{:>2} s] {}", step.seconds, step.instruction);
        let (start, drawn_before) = (Instant::now(), drawn());
        while start.elapsed() < Duration::from_secs(step.seconds) && !ended() {
            if step.until_cursor && !record.borrow().tally.positions.is_empty() {
                break;
            }
            turn();
        }
        results.push(Done {
            name: step.name,
            time: start.elapsed(),
            tally: std::mem::take(&mut record.borrow_mut().tally),
            drawn: drawn() - drawn_before,
        });
    }
    let record = record.borrow();
    let stopped = stop.load(Ordering::Relaxed);
    Ok(Report {
        text: summary(case, stopped, &record, &results),
        rows: rows(case, &record, &results),
    })
}

fn rows(case: Case, record: &Record, results: &[Done]) -> Vec<Row> {
    if !case.fluid {
        return Vec::new();
    }
    let negotiated = record.format.map_or_else(
        || "?".into(),
        |format| {
            let max = format.max_framerate();
            format!("{}/{}", max.num, max.denom)
        },
    );
    results
        .iter()
        .filter(|done| done.name != "entrar")
        .map(|done| {
            let per_second = |count: u32| f64::from(count) / done.time.as_secs_f64().max(0.001);
            Row {
                shape: case.shape,
                rate: case.rate,
                negotiated: negotiated.clone(),
                metadata: case.metadata,
                step: done.name,
                images: per_second(done.tally.images),
                notices: per_second(done.tally.empty),
                animation: per_second(done.drawn),
                pause: done.tally.pause,
                positions: done.tally.positions.len(),
            }
        })
        .collect()
}

/// La tabla final: una línea por límite y paso.
pub fn comparison(rows: &[Row]) -> String {
    let mut text = String::from("COMPARACIÓN (por segundo)\n");
    let _ = writeln!(
        text,
        "  {:<20} {:<11} {:<10} {:<13} {:>9} {:>8} {:>12} {:>10} {:>11}",
        "forma",
        "pedido",
        "acordado",
        "paso",
        "animación",
        "imágenes",
        "solo cursor",
        "pausa máx.",
        "posiciones"
    );
    for row in rows {
        let _ = writeln!(
            text,
            "  {:<20} {:<11} {:<10} {:<13} {:>9.1} {:>8.1} {:>12.1} {:>7} ms {:>11}{}",
            row.shape.title(),
            row.rate.title(),
            row.negotiated,
            row.step,
            row.animation,
            row.images,
            row.notices,
            row.pause.as_millis(),
            row.positions,
            if row.metadata && row.step == "con ratón" && row.positions < 50 {
                "  <- el ratón casi no se movió: repetir"
            } else {
                ""
            }
        );
    }
    text
}

fn summary(case: Case, stopped: bool, record: &Record, results: &[Done]) -> String {
    let mut text = format!("\nResumen: {}\n", case.shape.title());
    // Escribir en un `String` no falla.
    let _ = writeln!(text, "  Formato: {}", record.formats.join(" -> "));
    if case.shape == Shape::New {
        let respected = record.format.is_some_and(|f| f.size() == NEW_SIZE);
        let _ = writeln!(
            text,
            "  Tamaño pedido {}x{}: {}",
            NEW_SIZE.width,
            NEW_SIZE.height,
            if respected {
                "respetado"
            } else {
                "NO respetado"
            }
        );
    }
    if let Some((memory, stride)) = record.memory {
        let _ = writeln!(text, "  Memoria: {memory:?}, paso entre filas {stride}");
    }
    let _ = writeln!(text, "  Estados: {}", record.states.join(" -> "));
    if let Some(reason) = &record.ended {
        let _ = writeln!(text, "  INCOMPLETO, el flujo terminó: {reason}");
    } else if stopped {
        let _ = writeln!(text, "  INCOMPLETO: se cerró la sesión");
    }
    let _ = writeln!(
        text,
        "  {:<11} {:>8} {:>9} {:>13} {:>11} {:>8} {:>10}",
        "paso", "imágenes", "por seg.", "solo cursor", "posiciones", "dibujos", "inválidos"
    );
    for Done {
        name, time, tally, ..
    } in results
    {
        let _ = writeln!(
            text,
            "  {:<11} {:>8} {:>9.1} {:>13} {:>11} {:>8} {:>10}",
            name,
            tally.images,
            f64::from(tally.images) / time.as_secs_f64().max(0.001),
            tally.empty,
            tally.positions.len(),
            tally.drawings,
            tally.wrong
        );
    }
    if let Some(Done { tally, .. }) = results.iter().find(|done| done.name == "solo ratón") {
        let (question, count) = if case.metadata {
            ("posiciones del cursor", tally.positions.len())
        } else {
            ("imágenes", tally.images as usize)
        };
        let _ = writeln!(
            text,
            "  Al mover solo el ratón {} {question}: {count}.",
            if count > 10 {
                "SÍ llegan"
            } else {
                "NO llegan suficientes"
            }
        );
    }
    text
}

fn describe(format: &VideoInfoRaw) -> String {
    let (size, rate, max) = (format.size(), format.framerate(), format.max_framerate());
    format!(
        "{:?} {}x{}, frecuencia {}/{}, máxima {}/{}",
        format.format(),
        size.width,
        size.height,
        rate.num,
        rate.denom,
        max.num,
        max.denom
    )
}

/// Formatos que se aceptan. Sin modificadores, para recibir memoria compartida y no DMA-BUF.
fn formats(shape: Shape, rate: Rate) -> Object {
    let hertz = |num| Fraction { num, denom: 1 };
    let side = |width, height| Rectangle { width, height };
    let size = match shape {
        Shape::Copy => property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            side(1920, 1080),
            side(64, 64),
            side(16384, 16384)
        ),
        // Valor fijo: con un rango, GNOME podría elegir otro.
        Shape::New => property!(FormatProperties::VideoSize, Rectangle, NEW_SIZE),
    };
    let limit = match rate {
        Rate::Sixty => Some(60),
        Rate::Higher => Some(120),
        Rate::Unset => None,
    };
    let limit = limit.map(|limit| match shape {
        // Al copiar, GNOME no acepta más que la frecuencia de la pantalla.
        Shape::Copy => property!(
            FormatProperties::VideoMaxFramerate,
            Choice,
            Range,
            Fraction,
            hertz(limit),
            hertz(1),
            hertz(limit)
        ),
        Shape::New => property!(FormatProperties::VideoMaxFramerate, Fraction, hertz(limit)),
    });
    let mut object = object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA
        ),
        size,
        // 0/1: los cuadros llegan cuando algo cambia, no a ritmo fijo.
        property!(FormatProperties::VideoFramerate, Fraction, hertz(0)),
    );
    object.properties.extend(limit);
    object
}

/// Solo memoria compartida.
fn buffers() -> Object {
    let kinds = 1 << DataType::MemFd.as_raw();
    object!(
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        Property::new(
            sys::SPA_PARAM_BUFFERS_dataType,
            Value::Choice(ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Flags {
                    default: kinds,
                    flags: vec![kinds],
                },
            ))),
        ),
    )
}

/// Pide el cursor aparte, con un dibujo de hasta 1024x1024.
fn cursor_meta() -> Object {
    let bytes = |side: usize| {
        let headers = size_of::<sys::spa_meta_cursor>() + size_of::<sys::spa_meta_bitmap>();
        i32::try_from(headers + side * side * 4).unwrap_or(i32::MAX)
    };
    object!(
        SpaTypes::ObjectParamMeta,
        ParamType::Meta,
        Property::new(
            sys::SPA_PARAM_META_type,
            Value::Id(Id(sys::SPA_META_Cursor))
        ),
        Property::new(
            sys::SPA_PARAM_META_size,
            Value::Choice(ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Range {
                    default: bytes(64),
                    min: bytes(1),
                    max: bytes(1024),
                },
            ))),
        ),
    )
}

fn serialize(object: Object) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let (cursor, _) = PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))
        .map_err(|error| format!("{error:?}"))?;
    Ok(cursor.into_inner())
}
