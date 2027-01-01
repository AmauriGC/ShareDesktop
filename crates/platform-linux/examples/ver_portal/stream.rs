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

/// Tamaño que se pide para la pantalla nueva. Es distinto del habitual a propósito:
/// así se ve si GNOME lo respeta o usa el suyo.
const NEW_SIZE: Rectangle = Rectangle {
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

    /// Duración, nombre en el resumen e instrucción de cada paso.
    fn steps(self) -> &'static [(u64, &'static str, &'static str)] {
        match self {
            Self::Copy => &[
                (6, "quieto", "No toques nada."),
                (
                    8,
                    "solo ratón",
                    "Mueve SOLO el ratón, sin parar, sobre el escritorio vacío.",
                ),
                (8, "ventana", "Arrastra una ventana sin parar."),
            ],
            Self::New => &[
                (
                    12,
                    "preparar",
                    "Lleva el ratón a la pantalla nueva, normalmente a la derecha, y déjalo ahí.",
                ),
                (6, "quieto", "No toques nada."),
                (
                    8,
                    "solo ratón",
                    "Mueve SOLO el ratón, sin parar, dentro de la pantalla nueva.",
                ),
                (
                    15,
                    "ventana",
                    "Arrastra una ventana a la pantalla nueva y muévela dentro.",
                ),
            ],
        }
    }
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
        }
    }
}

/// Mira el flujo paso a paso y devuelve el resumen. Siempre termina sola.
pub fn watch(
    remote: OwnedFd,
    node: u32,
    shape: Shape,
    metadata: bool,
    stop: &AtomicBool,
) -> Result<String, String> {
    run(remote, node, shape, metadata, stop).map_err(|error| error.to_string())
}

fn run(
    remote: OwnedFd,
    node: u32,
    shape: Shape,
    metadata: bool,
    stop: &AtomicBool,
) -> Result<String, Box<dyn std::error::Error>> {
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

    let offer = serialize(formats(shape))?;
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

    let mut results = Vec::new();
    for &(seconds, name, instruction) in shape.steps() {
        if ended() {
            break;
        }
        println!("[{seconds:>2} s] {instruction}");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) && !ended() {
            turn();
        }
        let tally = std::mem::take(&mut record.borrow_mut().tally);
        results.push((name, start.elapsed(), tally));
    }
    let record = record.borrow();
    let stopped = stop.load(Ordering::Relaxed);
    Ok(summary(shape, metadata, stopped, &record, &results))
}

fn summary(
    shape: Shape,
    metadata: bool,
    stopped: bool,
    record: &Record,
    results: &[(&str, Duration, Tally)],
) -> String {
    let mut text = format!("\nResumen: {}\n", shape.title());
    // Escribir en un `String` no falla.
    let _ = writeln!(text, "  Formato: {}", record.formats.join(" -> "));
    if shape == Shape::New {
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
    for (name, time, tally) in results {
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
    if let Some((_, _, tally)) = results.iter().find(|(name, ..)| *name == "solo ratón") {
        let (question, count) = if metadata {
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
fn formats(shape: Shape) -> Object {
    let (size, rate) = match shape {
        Shape::Copy => (
            property!(
                FormatProperties::VideoSize,
                Choice,
                Range,
                Rectangle,
                Rectangle {
                    width: 1920,
                    height: 1080
                },
                Rectangle {
                    width: 64,
                    height: 64
                },
                Rectangle {
                    width: 16384,
                    height: 16384
                }
            ),
            property!(
                FormatProperties::VideoMaxFramerate,
                Choice,
                Range,
                Fraction,
                Fraction { num: 60, denom: 1 },
                Fraction { num: 1, denom: 1 },
                Fraction { num: 60, denom: 1 }
            ),
        ),
        // Valores fijos: con un rango, GNOME podría elegir otros.
        Shape::New => (
            property!(FormatProperties::VideoSize, Rectangle, NEW_SIZE),
            property!(
                FormatProperties::VideoMaxFramerate,
                Fraction,
                Fraction { num: 60, denom: 1 }
            ),
        ),
    };
    object!(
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
        property!(
            FormatProperties::VideoFramerate,
            Fraction,
            Fraction { num: 0, denom: 1 }
        ),
        rate,
    )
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
