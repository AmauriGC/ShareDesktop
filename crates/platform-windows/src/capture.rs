use sharedesktop_video::{FrameSource, Kind, Screen, ScreenCapture, SourceError, Wanted};
use windows::{
    Win32::{
        Graphics::Dxgi::{
            Common::{DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED},
            CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, DXGI_OUTPUT_DESC, IDXGIAdapter1,
            IDXGIFactory1, IDXGIOutput,
        },
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
    },
    core::Result,
};

use crate::duplication::DuplicationSource;

/// Captura con DXGI Desktop Duplication.
#[derive(Debug)]
pub struct WindowsCapture(());

impl WindowsCapture {
    pub fn new() -> Self {
        // SAFETY: solo cambia un ajuste del proceso y no recibe punteros. Si ya
        // estaba fijado devuelve un error, que no impide capturar.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self(())
    }
}

impl Default for WindowsCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenCapture for WindowsCapture {
    fn kinds(&self) -> std::result::Result<Vec<Kind>, SourceError> {
        Ok(vec![Kind::Copy])
    }

    fn screens(&self) -> std::result::Result<Option<Vec<Screen>>, SourceError> {
        let outputs = outputs().map_err(|error| failed(&error))?;
        Ok(Some((1..).zip(&outputs).map(screen).collect()))
    }

    fn open(&mut self, wanted: Wanted) -> std::result::Result<Box<dyn FrameSource>, SourceError> {
        let outputs = outputs().map_err(|error| failed(&error))?;
        let output = match wanted {
            Wanted::Screen(number) => (1..).zip(outputs).find(|(n, _)| *n == number),
            Wanted::Chosen => (1..).zip(outputs).find(|(_, output)| {
                // La principal empieza siempre en el origen.
                (output.position(), output.size().0 > 0) == ((0, 0), true)
            }),
            Wanted::New => {
                let reason = "aquí todavía no se puede añadir una pantalla nueva";
                return Err(SourceError::Failed(reason.into()));
            }
        };
        let (_, output) =
            output.ok_or_else(|| SourceError::Failed("no existe esa pantalla".into()))?;
        Ok(Box::new(DuplicationSource::open(output)?))
    }
}

pub fn failed(error: &windows::core::Error) -> SourceError {
    SourceError::Failed(format!("{} ({})", error.message(), error.code()))
}

fn screen((number, output): (u32, &Output)) -> Screen {
    Screen {
        number,
        name: output.name(),
        size: output.size(),
        position: output.position(),
    }
}

/// Una pantalla activa y la GPU a la que está conectada.
pub struct Output {
    pub adapter: IDXGIAdapter1,
    pub output: IDXGIOutput,
    desc: DXGI_OUTPUT_DESC,
}

impl Output {
    pub fn name(&self) -> String {
        let name = &self.desc.DeviceName;
        let len = name
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(name.len());
        String::from_utf16_lossy(&name[..len])
    }

    pub fn size(&self) -> (u32, u32) {
        let area = self.desc.DesktopCoordinates;
        (
            area.right.abs_diff(area.left),
            area.bottom.abs_diff(area.top),
        )
    }

    pub fn position(&self) -> (i32, i32) {
        let area = self.desc.DesktopCoordinates;
        (area.left, area.top)
    }

    pub fn is_rotated(&self) -> bool {
        ![DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED].contains(&self.desc.Rotation)
    }
}

/// Pantallas que forman parte del escritorio, en el orden de Windows.
pub fn outputs() -> Result<Vec<Output>> {
    // SAFETY: no recibe punteros; la fábrica se libera sola al soltarla.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
    let mut found = Vec::new();
    for index in 0.. {
        // SAFETY: `factory` es válida y el índice puede ser cualquiera.
        let Some(adapter) = end_of_list(unsafe { factory.EnumAdapters1(index) })? else {
            break;
        };
        for index in 0.. {
            // SAFETY: `adapter` es válido y el índice puede ser cualquiera.
            let Some(output) = end_of_list(unsafe { adapter.EnumOutputs(index) })? else {
                break;
            };
            // SAFETY: `output` es válida y el resultado se devuelve por valor.
            let desc = unsafe { output.GetDesc() }?;
            if desc.AttachedToDesktop.as_bool() {
                found.push(Output {
                    adapter: adapter.clone(),
                    output,
                    desc,
                });
            }
        }
    }
    Ok(found)
}

fn end_of_list<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(item) => Ok(Some(item)),
        Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => Ok(None),
        Err(error) => Err(error),
    }
}
