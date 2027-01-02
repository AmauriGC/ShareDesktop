//! Recibe las imágenes de PipeWire en su propio hilo y deja la más nueva en `Shared`.

use std::{
    ffi::c_int,
    ptr::NonNull,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use pipewire::{
    channel,
    context::ContextRc,
    keys,
    main_loop::MainLoopRc,
    properties::properties,
    spa::{
        param::{ParamType, video::VideoInfoRaw},
        pod::Pod,
        sys,
        utils::Direction,
    },
    stream::{Stream, StreamBox, StreamFlags, StreamState},
    sys::pw_buffer,
};

use crate::{
    format::{self, Claimed},
    keeper::WITHDRAWN,
    portal::Remote,
    shared::{Image, Shared},
};

/// Una espera mayor no es creíble: la hora no venía del mismo reloj.
const MAX_WAITED: Duration = Duration::from_secs(1);

/// La captura en marcha. Al soltarla termina, y con ella las copias de la pantalla.
pub struct Capture {
    stop: channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// `new_screen` es el tamaño de la pantalla que hay que crear, si no existe ya.
    pub fn start(
        remote: Remote,
        shared: Arc<Shared>,
        new_screen: Option<(u32, u32)>,
    ) -> Result<Self, String> {
        let session = shared.session();
        let (stop, stopped) = channel::channel();
        let thread = std::thread::Builder::new()
            .name("captura".into())
            .spawn(move || {
                if let Err(error) = run(remote, session, &shared, new_screen, stopped) {
                    shared.cut(session, format!("PipeWire falló: {error}"));
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Si falla es que ya terminó.
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Receiver {
    shared: Arc<Shared>,
    /// Qué captura es, para que un aviso atrasado no corte la siguiente.
    session: u64,
    main_loop: MainLoopRc,
    size: Option<(u32, u32)>,
}

impl Receiver {
    fn cut(&self, reason: &str) {
        self.shared.cut(self.session, reason);
        self.main_loop.quit();
    }
}

fn run(
    remote: Remote,
    session: u64,
    shared: &Arc<Shared>,
    new_screen: Option<(u32, u32)>,
    stopped: channel::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Remote { connection, node } = remote;
    pipewire::init();
    let main_loop = MainLoopRc::new(None)?;
    let _stopped = stopped.attach(main_loop.loop_(), {
        let main_loop = main_loop.clone();
        move |()| main_loop.quit()
    });
    let context = ContextRc::new(&main_loop, None)?;
    let core = context.connect_fd_rc(connection, None)?;
    let stream = StreamBox::new(
        &core,
        "sharedesktop",
        properties! {
            *keys::MEDIA_TYPE => "Video",
            *keys::MEDIA_CATEGORY => "Capture",
            *keys::MEDIA_ROLE => "Screen",
        },
    )?;
    // Cuando GNOME deja de compartir, el flujo solo se queda quieto: lo que avisa es que
    // su nodo desaparece.
    let registry = core.get_registry()?;
    let _removed = registry
        .add_listener_local()
        .global_remove({
            let (shared, main_loop) = (shared.clone(), main_loop.clone());
            move |id| {
                if id == node {
                    shared.cut(session, WITHDRAWN);
                    main_loop.quit();
                }
            }
        })
        .register();
    let replies = format::replies()?;
    let receiver = Receiver {
        shared: shared.clone(),
        session,
        main_loop: main_loop.clone(),
        size: None,
    };
    let _listener = stream
        .add_local_listener_with_user_data(receiver)
        .state_changed(|_, receiver, _, new| match new {
            // Ninguno de los dos tiene vuelta atrás: haría falta otra captura.
            StreamState::Error(error) => {
                receiver.cut(&format!("el sistema cortó la imagen: {error}"));
            }
            StreamState::Unconnected => receiver.cut("el sistema cortó la imagen"),
            _ => {}
        })
        .param_changed(move |stream, receiver, id, param| {
            let Some(param) = param.filter(|_| id == ParamType::Format.as_raw()) else {
                return;
            };
            let mut format = VideoInfoRaw::new();
            receiver.size = format
                .parse(param)
                .ok()
                .and_then(|_| format::accepted_size(&format));
            if receiver.size.is_none() {
                return receiver.cut("el formato de la imagen no está admitido");
            }
            let mut params: Vec<&Pod> = replies.iter().filter_map(|b| Pod::from_bytes(b)).collect();
            if let Err(error) = stream.update_params(&mut params) {
                receiver.cut(&format!("PipeWire falló: {error}"));
            }
        })
        .process(|stream, receiver| receive(stream, receiver))
        .register()?;

    let offer = format::offer(new_screen)?;
    let mut params = [Pod::from_bytes(&offer).ok_or("formato mal construido")?];
    stream.connect(
        Direction::Input,
        Some(node),
        StreamFlags::AUTOCONNECT | StreamFlags::DONT_RECONNECT | StreamFlags::MAP_BUFFERS,
        &mut params,
    )?;
    main_loop.run();
    Ok(())
}

/// Recoge todo lo que haya llegado y copia solo la imagen más nueva.
fn receive(stream: &Stream, receiver: &Receiver) {
    let captured = Instant::now();
    let Some(size) = receiver.size else { return };
    let mut newest = None;
    while let Some(buffer) = Taken::next(stream) {
        if let Some(cursor) = buffer.meta(sys::SPA_META_Cursor) {
            receiver.shared.put_cursor(cursor);
        }
        if buffer.pixels(size).is_some() {
            // El anterior vuelve a PipeWire sin copiarse.
            newest = Some(buffer);
        }
    }
    let Some(buffer) = newest else { return };
    let Some((source, stride)) = buffer.pixels(size) else {
        return;
    };
    let waited = waited(&buffer);
    // La memoria es de otro proceso: se copia una vez y solo se usa la copia.
    let mut pixels = receiver.shared.spare();
    pixels.clear();
    pixels.extend_from_slice(source);
    receiver.shared.put_image(Image {
        pixels,
        stride,
        size,
        captured,
        copy: captured.elapsed(),
        waited,
    });
}

/// Desde que GNOME empezó a copiar la imagen hasta ahora. Incluye leerla de la GPU.
fn waited(buffer: &Taken<'_>) -> Option<Duration> {
    let header = buffer.meta(sys::SPA_META_Header)?;
    let start = i64::from_ne_bytes(*header.get(8..)?.first_chunk()?);
    let start = Duration::from_nanos(u64::try_from(start).ok().filter(|&start| start > 0)?);
    let waited = monotonic()?.checked_sub(start)?;
    (waited < MAX_WAITED).then_some(waited)
}

/// El reloj con el que GNOME marca las imágenes. `Instant` usa el mismo, pero no deja ver
/// su valor.
fn monotonic() -> Option<Duration> {
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, time: *mut sys::timespec) -> c_int;
    }
    const CLOCK_MONOTONIC: c_int = 1;
    let mut time = sys::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: es la función de la biblioteca de C, que Rust ya enlaza, y el puntero es a
    // una variable local.
    let result = unsafe { clock_gettime(CLOCK_MONOTONIC, &mut time) };
    let nanos = u32::try_from(time.tv_nsec).ok()?;
    (result == 0).then_some(Duration::new(u64::try_from(time.tv_sec).ok()?, nanos))
}

/// Un búfer de PipeWire, que se le devuelve al soltarlo.
struct Taken<'a> {
    buffer: NonNull<pw_buffer>,
    stream: &'a Stream,
}

impl<'a> Taken<'a> {
    fn next(stream: &'a Stream) -> Option<Self> {
        // SAFETY: el flujo es válido y el búfer se devuelve una sola vez, en `drop`.
        let buffer = unsafe { stream.dequeue_raw_buffer() };
        NonNull::new(buffer).map(|buffer| Self { buffer, stream })
    }

    fn spa(&self) -> Option<&sys::spa_buffer> {
        // SAFETY: PipeWire no toca el búfer hasta que se le devuelve.
        let buffer = unsafe { self.buffer.as_ref() }.buffer;
        // SAFETY: es nulo o apunta a una estructura que vive tanto como el búfer.
        unsafe { buffer.as_ref() }
    }

    /// Los datos añadidos de ese tipo, con el tamaño que se negoció.
    fn meta(&self, kind: u32) -> Option<&[u8]> {
        let buffer = self.spa()?;
        if buffer.metas.is_null() {
            return None;
        }
        let count = usize::try_from(buffer.n_metas).ok()?;
        // SAFETY: `metas` apunta a `n_metas` estructuras, que crea la biblioteca de
        // PipeWire en este proceso.
        let metas = unsafe { std::slice::from_raw_parts(buffer.metas, count) };
        let meta = metas.iter().find(|meta| meta.type_ == kind)?;
        if meta.data.is_null() {
            return None;
        }
        let size = usize::try_from(meta.size).ok()?;
        // SAFETY: PipeWire reservó `size` bytes en `data`, mapeados mientras el búfer
        // siga en uso. GNOME no los cambia hasta que se le devuelve.
        Some(unsafe { std::slice::from_raw_parts(meta.data.cast::<u8>(), size) })
    }

    /// Los bytes de la imagen y lo que mide cada fila. `None` si solo trae el cursor o
    /// si no cuadra con el tamaño acordado.
    fn pixels(&self, size: (u32, u32)) -> Option<(&[u8], usize)> {
        let buffer = self.spa()?;
        if buffer.n_datas == 0 {
            return None;
        }
        // SAFETY: `datas` es nulo o apunta a `n_datas` estructuras, al menos una.
        let data = unsafe { buffer.datas.as_ref() }?;
        // SAFETY: es nulo o apunta a una estructura que vive tanto como el búfer.
        let chunk = unsafe { data.chunk.as_ref() }?;
        if chunk.flags & sys::SPA_CHUNK_FLAG_CORRUPTED.cast_signed() != 0 || data.data.is_null() {
            return None;
        }
        let available = usize::try_from(data.maxsize).ok()?;
        let claimed = Claimed {
            offset: chunk.offset,
            size: chunk.size,
            stride: chunk.stride,
        };
        let (range, stride) = claimed.check(size, available)?;
        // SAFETY: con `MAP_BUFFERS`, PipeWire mapeó `maxsize` bytes en `data` hasta que
        // se le devuelva el búfer, y `check` comprobó que el rango cabe.
        let start = unsafe { data.data.cast::<u8>().add(range.start) };
        // SAFETY: igual que arriba. GNOME no escribe en él hasta recuperarlo.
        let pixels = unsafe { std::slice::from_raw_parts(start, range.len()) };
        Some((pixels, stride))
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        // SAFETY: salió de este mismo flujo y nadie más lo devuelve.
        unsafe { self.stream.queue_raw_buffer(self.buffer.as_ptr()) };
    }
}
