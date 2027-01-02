use std::sync::Arc;

use sharedesktop_video::{FrameSource, Kind, Screen, ScreenCapture, SourceError, Wanted};

use crate::{lock, portal, portal::Portal, shared::Shared, source::PortalSource};

/// Dónde se guarda el permiso para no preguntar cada vez. Es de un solo uso.
///
/// Con él se captura la pantalla sin diálogo: no debe aparecer en mensajes ni registros.
pub trait Remember: Send {
    /// Lo saca de donde esté guardado.
    fn take(&mut self) -> Option<String>;
    fn save(&mut self, token: &str);
}

/// Captura con el portal de escritorio. La pantalla la elige la persona.
#[derive(Default)]
pub struct LinuxCapture {
    remember: Option<Box<dyn Remember>>,
}

impl LinuxCapture {
    /// Sin `remember`, el sistema pregunta siempre.
    pub fn new(remember: Option<Box<dyn Remember>>) -> Self {
        Self { remember }
    }
}

impl ScreenCapture for LinuxCapture {
    fn kinds(&self) -> Result<Vec<Kind>, SourceError> {
        let can_copy = portal::can_copy().map_err(SourceError::Failed)?;
        Ok(can_copy.then_some(Kind::Copy).into_iter().collect())
    }

    fn screens(&self) -> Result<Option<Vec<Screen>>, SourceError> {
        Ok(None)
    }

    fn open(&mut self, wanted: Wanted) -> Result<Box<dyn FrameSource>, SourceError> {
        if wanted != Wanted::Chosen {
            return Err(SourceError::Failed(
                "en este sistema la pantalla se elige en su diálogo".into(),
            ));
        }
        let shared = Arc::new(Shared::default());
        // Antes de pedir permiso: si no se puede saber, no se comparte.
        let lock = lock::watch(shared.clone()).map_err(|reason| {
            SourceError::Failed(format!(
                "no se puede saber si la sesión está bloqueada: {reason}"
            ))
        })?;
        let portal = Portal::open(shared.clone(), self.remember.take())?;
        Ok(Box::new(PortalSource::open(
            shared,
            Box::new(portal),
            Some(lock),
        )?))
    }
}
