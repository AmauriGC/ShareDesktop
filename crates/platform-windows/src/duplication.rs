use std::{
    thread,
    time::{Duration, Instant},
};

use sharedesktop_video::{
    Captured, Compositor, FrameSource, I420Frame, SourceError, Timing, color::BgraView, video_size,
};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_INVALIDARG, HMODULE},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
                DXGI_ERROR_INVALID_CALL, DXGI_ERROR_NOT_CURRENTLY_AVAILABLE,
                DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_WAIT_TIMEOUT,
                DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_POINTER_SHAPE_INFO, IDXGIOutput1,
                IDXGIOutputDuplication, IDXGIResource,
            },
        },
        System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
    core::{Error, Interface, Result},
};

use crate::{
    capture::{Output, failed, outputs},
    cursor,
};

/// Pausa entre intentos de recuperar la captura.
const RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// Una forma de puntero mayor que esto no es creíble.
const MAX_POINTER_BYTES: u32 = 4 * 1024 * 1024;

/// Copia de una pantalla, que se vuelve a crear cada vez que Windows la retira.
pub struct DuplicationSource {
    /// Nombre de Windows. El número puede cambiar al conectar otra pantalla.
    name: String,
    size: (usize, usize),
    compositor: Compositor,
    /// Falso hasta recibir la primera imagen, o después de olvidarla.
    has_image: bool,
    session: Option<Session>,
    retry_at: Instant,
}

impl DuplicationSource {
    pub fn open(output: Output) -> std::result::Result<Self, SourceError> {
        let name = output.name();
        let size = supported_size(&output)?;
        let session = match Session::new(&output) {
            Ok(session) => Some(session),
            // Se puede abrir con la sesión bloqueada: se recuperará después.
            Err(error) if error.code() == E_ACCESSDENIED => None,
            Err(error) => return Err(failed(&error)),
        };
        Ok(Self {
            name,
            size,
            compositor: Compositor::new(size.0, size.1)?,
            has_image: false,
            session,
            retry_at: Instant::now(),
        })
    }

    /// Vuelve a crear la captura. `None` si todavía no hay acceso.
    fn reopen(&mut self) -> std::result::Result<Option<Captured>, SourceError> {
        self.retry_at = Instant::now() + RETRY_INTERVAL;
        let outputs = match outputs() {
            Ok(outputs) => outputs,
            Err(error) if is_temporary(&error) => return Ok(None),
            Err(error) => return Err(failed(&error)),
        };
        // Al suspender o cambiar de modo, la pantalla desaparece un momento.
        let Some(output) = outputs
            .into_iter()
            .find(|output| output.name() == self.name)
        else {
            return Ok(None);
        };
        let size = supported_size(&output)?;
        let resized = size != self.size;
        if resized {
            self.size = size;
            self.has_image = false;
            self.compositor = Compositor::new(size.0, size.1)?;
        }
        match Session::new(&output) {
            Ok(session) => self.session = Some(session),
            Err(error) if is_temporary(&error) => {}
            Err(error) => return Err(failed(&error)),
        }
        Ok(match (&self.session, resized) {
            (_, true) => Some(Captured::SizeChanged),
            (Some(_), false) => Some(Captured::Unchanged),
            (None, false) => None,
        })
    }
}

impl FrameSource for DuplicationSource {
    fn size(&self) -> (usize, usize) {
        self.size
    }

    fn next(
        &mut self,
        _tick: u64,
        timeout: Duration,
    ) -> std::result::Result<Captured, SourceError> {
        if self.session.is_none() {
            let wait = self.retry_at.saturating_duration_since(Instant::now());
            if wait > timeout {
                thread::sleep(timeout);
                return Ok(Captured::Unavailable);
            }
            thread::sleep(wait);
            match self.reopen()? {
                None => return Ok(Captured::Unavailable),
                Some(Captured::SizeChanged) => return Ok(Captured::SizeChanged),
                Some(_) => {}
            }
        }
        let Some(session) = &mut self.session else {
            return Ok(Captured::Unavailable);
        };
        match session.next(timeout, &mut self.compositor, self.has_image) {
            Ok(Some(timing)) => {
                self.has_image = true;
                Ok(Captured::New(timing))
            }
            Ok(None) => Ok(Captured::Unchanged),
            Err(error) if is_temporary(&error) => {
                self.session = None;
                self.retry_at = Instant::now();
                Ok(Captured::Unavailable)
            }
            Err(error) => {
                self.session = None;
                Err(failed(&error))
            }
        }
    }

    fn image(&self) -> Option<&I420Frame> {
        self.has_image.then(|| self.compositor.image())
    }

    /// También suelta la captura: así Windows entrega la pantalla completa al
    /// volver a pedirla y no queda ninguna copia en memoria.
    fn discard(&mut self) {
        self.session = None;
        self.retry_at = Instant::now();
        self.has_image = false;
        self.compositor.clear();
    }
}

fn supported_size(output: &Output) -> std::result::Result<(usize, usize), SourceError> {
    if output.is_rotated() {
        return Err(SourceError::Unsupported(
            "está girada; usa la orientación horizontal de Windows".into(),
        ));
    }
    let (width, height) = output.size();
    Ok(video_size(width as usize, height as usize)?)
}

/// Fallos normales al bloquear la sesión, cambiar de modo, suspender o reiniciar
/// el controlador de la GPU.
fn is_temporary(error: &Error) -> bool {
    [
        DXGI_ERROR_ACCESS_LOST,
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_INVALID_CALL,
        DXGI_ERROR_NOT_CURRENTLY_AVAILABLE,
        DXGI_ERROR_SESSION_DISCONNECTED,
        DXGI_ERROR_UNSUPPORTED,
        E_ACCESSDENIED,
        E_INVALIDARG,
    ]
    .contains(&error.code())
}

/// Objetos de Windows de una captura en marcha.
struct Session {
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    /// Copia de la pantalla, sin puntero, que la CPU puede leer.
    staging: ID3D11Texture2D,
    width: u32,
    height: u32,
    /// Si `staging` ya tiene una imagen completa.
    filled: bool,
    clock_frequency: i64,
}

impl Session {
    fn new(output: &Output) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY: `adapter` es válido y los dos resultados apuntan a variables
        // locales que siguen vivas durante la llamada.
        unsafe {
            D3D11CreateDevice(
                &output.adapter,
                // Obligatorio cuando se indica el adaptador.
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }?;
        let (Some(device), Some(context)) = (device, context) else {
            return Err(DXGI_ERROR_UNSUPPORTED.into());
        };
        let output1: IDXGIOutput1 = output.output.cast()?;
        // SAFETY: `device` se creó en el adaptador al que está conectada la salida.
        let duplication = unsafe { output1.DuplicateOutput(&device) }?;

        let (width, height) = output.size();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        // SAFETY: `desc` y `staging` son locales y siguen vivas durante la llamada.
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut staging)) }?;
        let staging = staging.ok_or(DXGI_ERROR_UNSUPPORTED)?;

        let mut clock_frequency = 0;
        // SAFETY: el puntero es a una variable local.
        unsafe { QueryPerformanceFrequency(&mut clock_frequency) }?;
        Ok(Self {
            context,
            duplication,
            staging,
            width,
            height,
            filled: false,
            clock_frequency,
        })
    }

    /// Espera un cambio y actualiza la imagen. `None` si no cambió nada visible.
    fn next(
        &mut self,
        timeout: Duration,
        compositor: &mut Compositor,
        has_image: bool,
    ) -> Result<Option<Timing>> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        let timeout = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: los punteros son a variables locales. El cuadro anterior ya se
        // soltó: `take` lo hace siempre antes de volver.
        match unsafe {
            self.duplication
                .AcquireNextFrame(timeout, &mut info, &mut resource)
        } {
            Ok(()) => {}
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(error) => return Err(error),
        }
        let captured = Instant::now();
        let waited = self.since(info.LastPresentTime);
        let taken = self.take(&info, resource, compositor);
        // SAFETY: hay un cuadro adquirido y ya no se usa.
        let released = unsafe { self.duplication.ReleaseFrame() };
        let new_screen = taken?;
        released?;

        // Mientras no llegue una imagen completa no hay dónde dibujar el puntero.
        if !self.filled || !(new_screen || info.LastMouseUpdateTime != 0) {
            return Ok(None);
        }
        let mapped = MappedScreen::new(self)?;
        let ready = Instant::now();
        let screen = mapped.view().ok_or(DXGI_ERROR_INVALID_CALL)?;
        if new_screen || !has_image {
            compositor.draw_screen(&screen);
        } else if !compositor.move_pointer(&screen) {
            return Ok(None);
        }
        Ok(Some(Timing {
            captured,
            capture: ready - captured,
            convert: ready.elapsed(),
            waited,
        }))
    }

    /// Copia lo que trae el cuadro adquirido. Devuelve si la pantalla cambió.
    fn take(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
        compositor: &mut Compositor,
    ) -> Result<bool> {
        if info.LastMouseUpdateTime != 0 {
            let position = info.PointerPosition;
            compositor.set_position(
                position
                    .Visible
                    .as_bool()
                    .then_some((position.Position.x, position.Position.y)),
            );
        }
        if info.PointerShapeBufferSize != 0 {
            self.take_pointer(info.PointerShapeBufferSize, compositor)?;
        }
        // Sin hora de presentación la imagen no cambió: solo el puntero.
        let Some(resource) = resource.filter(|_| info.LastPresentTime != 0) else {
            return Ok(false);
        };
        let texture: ID3D11Texture2D = resource.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `texture` es válida y `desc` es local.
        unsafe { texture.GetDesc(&mut desc) };
        if (desc.Width, desc.Height, desc.Format)
            != (self.width, self.height, DXGI_FORMAT_B8G8R8A8_UNORM)
        {
            // Cambió el modo: hay que crear otra captura.
            return Err(DXGI_ERROR_ACCESS_LOST.into());
        }
        // SAFETY: las dos texturas son del mismo dispositivo y tienen el mismo
        // tamaño y formato, como se acaba de comprobar.
        unsafe { self.context.CopyResource(&self.staging, &texture) };
        self.filled = true;
        Ok(true)
    }

    fn take_pointer(&self, len: u32, compositor: &mut Compositor) -> Result<()> {
        let len = len.min(MAX_POINTER_BYTES);
        let mut data = vec![0_u8; len as usize];
        let mut required = 0;
        let mut info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        // SAFETY: `data` tiene exactamente `len` bytes y los otros dos punteros
        // son a variables locales. Hay un cuadro adquirido.
        unsafe {
            self.duplication.GetFramePointerShape(
                len,
                data.as_mut_ptr().cast(),
                &mut required,
                &mut info,
            )
        }?;
        if let Some(pointer) = cursor::pointer(&info, &data) {
            compositor.set_pointer(pointer);
        }
        Ok(())
    }

    /// Tiempo desde un instante del reloj de Windows. `None` si no hay dato.
    fn since(&self, counter: i64) -> Option<Duration> {
        let mut now = 0;
        // SAFETY: el puntero es a una variable local.
        unsafe { QueryPerformanceCounter(&mut now) }.ok()?;
        let elapsed = u128::try_from(now.checked_sub(counter)?).ok()?;
        let frequency = u128::try_from(self.clock_frequency).ok()?;
        let micros = (elapsed * 1_000_000).checked_div(frequency)?;
        (counter != 0).then_some(Duration::from_micros(u64::try_from(micros).ok()?))
    }
}

/// Acceso de lectura a la copia de la pantalla. Se cierra al soltarlo.
struct MappedScreen<'a> {
    session: &'a Session,
    data: D3D11_MAPPED_SUBRESOURCE,
}

impl<'a> MappedScreen<'a> {
    fn new(session: &'a Session) -> Result<Self> {
        let mut data = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: `staging` se creó para lectura desde la CPU, su único nivel es
        // el 0 y `data` es local. Espera a que termine la copia de la GPU.
        unsafe {
            session
                .context
                .Map(&session.staging, 0, D3D11_MAP_READ, 0, Some(&mut data))
        }?;
        Ok(Self { session, data })
    }

    fn view(&self) -> Option<BgraView<'_>> {
        let (width, height) = (self.session.width as usize, self.session.height as usize);
        let stride = self.data.RowPitch as usize;
        if self.data.pData.is_null() || stride < width * 4 {
            return None;
        }
        // SAFETY: Windows entrega `height` filas separadas por `RowPitch` bytes, y
        // la última tiene al menos `width * 4`. La memoria sigue siendo válida y
        // nadie la escribe hasta `Unmap`, que ocurre al soltar `self`.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                self.data.pData.cast::<u8>(),
                stride * (height - 1) + width * 4,
            )
        };
        BgraView::new(bytes, stride, width, height)
    }
}

impl Drop for MappedScreen<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` abrió este acceso y nadie más lo cierra.
        unsafe { self.session.context.Unmap(&self.session.staging, 0) };
    }
}
