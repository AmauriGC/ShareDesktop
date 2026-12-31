//! Único sitio donde el host elige según el sistema operativo.

use sharedesktop_video::{ScreenCapture, SourceError};

#[cfg(windows)]
pub fn screen_capture() -> Result<Box<dyn ScreenCapture>, SourceError> {
    Ok(Box::new(
        sharedesktop_platform_windows::WindowsCapture::new(),
    ))
}

#[cfg(not(windows))]
pub fn screen_capture() -> Result<Box<dyn ScreenCapture>, SourceError> {
    Err(SourceError::Failed(
        "todavía no está disponible en este sistema".into(),
    ))
}
