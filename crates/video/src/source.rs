use std::{
    fmt,
    time::{Duration, Instant},
};

use crate::{I420Frame, MAX_HEIGHT, MAX_WIDTH, MIN_SIDE, VideoError, check_size};

/// Lo que se puede compartir de un escritorio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Una pantalla que ya existe.
    Copy,
    /// Una pantalla nueva, que solo se ve en el otro equipo.
    Extend,
}

/// Lo que se pide abrir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// Por su número, donde se pueden enumerar.
    Screen(u32),
    /// La principal o, donde elige la persona, la que marque en el diálogo del sistema.
    Chosen,
    /// Una nueva. Aparece con el primer receptor, del tamaño que diga `fit`.
    New,
}

/// Lo que ofrece cada sistema para capturar la pantalla.
pub trait ScreenCapture {
    /// Lo que se puede compartir aquí. Solo consulta: nunca pide permiso.
    fn kinds(&self) -> Result<Vec<Kind>, SourceError>;

    /// `None` si el sistema no deja enumerarlas y elige el usuario.
    fn screens(&self) -> Result<Option<Vec<Screen>>, SourceError>;

    /// Puede abrir un diálogo del sistema y esperar la respuesta.
    fn open(&mut self, wanted: Wanted) -> Result<Box<dyn FrameSource>, SourceError>;
}

/// Una fuente de imágenes abierta: el patrón o la pantalla de cualquier sistema.
///
/// No exige `Send`: se abre y se usa en el mismo hilo.
pub trait FrameSource {
    /// Tamaño del video, ya recortado a lados pares.
    fn size(&self) -> (usize, usize);

    /// Lo que mide la pantalla del receptor que se acaba de conectar. Una pantalla nueva se
    /// crea o cambia a ese tamaño; las demás no lo usan.
    fn fit(&mut self, _screen: (usize, usize)) {}

    /// Espera como máximo `timeout` a que haya una imagen nueva y la guarda.
    ///
    /// Si se acumularon varias, usa la más nueva. `tick` es el turno del host;
    /// solo lo necesitan las fuentes que generan su propio movimiento.
    ///
    /// Después de `Captured::Unavailable` o `Captured::Hidden`, lo primero que llega al
    /// recuperar el acceso es `Captured::New` o `Captured::SizeChanged`. Puede haber antes
    /// algún `Captured::Unchanged`, que no significa que la imagen siga al día.
    fn next(&mut self, tick: u64, timeout: Duration) -> Result<Captured, SourceError>;

    /// La última imagen, con el puntero dibujado. `None` si no hay ninguna.
    fn image(&self) -> Option<&I420Frame>;

    /// Olvida la última imagen. La próxima llega completa, como `Captured::New`.
    fn discard(&mut self);

    /// Si el sistema terminó la captura, por qué. Se consulta seguido mientras no hay
    /// receptor, y ahí una pantalla nueva que se perdió al bloquear se vuelve a crear.
    fn ended(&mut self) -> Option<SourceError> {
        None
    }

    /// Lo que cambió en el acceso a la pantalla desde la última consulta, para contárselo a
    /// la persona. Se consulta también sin receptor.
    fn access_changed(&mut self) -> Option<Access> {
        None
    }

    /// Imágenes que entregó el sistema desde que se abrió, también las que nadie llegó a
    /// usar. `None` si no se sabe. Comparada con lo enviado, dice si limita la captura.
    fn delivered(&self) -> Option<u64> {
        None
    }

    /// Es una imagen generada para probar la conexión, no una pantalla.
    fn is_test_image(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Captured {
    New(Timing),
    /// Sigue valiendo la última imagen.
    Unchanged,
    /// Sin acceso por ahora, por ejemplo con la sesión bloqueada. Se puede
    /// seguir llamando a `next` hasta que vuelva.
    Unavailable,
    /// La sesión se bloqueó o el sistema cortó la captura en ese momento. Hay que dejar de
    /// mostrar la pantalla ya, sin esperar como con `Unavailable`. Puede volver.
    Hidden(Instant),
    /// `size` ya da el tamaño nuevo y la fuente sigue abierta.
    SizeChanged,
}

/// Si se puede mostrar la pantalla elegida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Open,
    /// La sesión está bloqueada. Vuelve sola al desbloquear.
    Locked {
        /// Lo que tardó en saberse, si antes se cortó la captura.
        lag: Option<Duration>,
    },
    /// Después de un bloqueo, el sistema pregunta otra vez qué pantalla compartir.
    Asking,
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Cuándo entregó el sistema la imagen.
    pub captured: Instant,
    /// Tiempo en generarla o traerla a la memoria del programa.
    pub capture: Duration,
    /// Tiempo en convertirla a I420.
    pub convert: Duration,
    /// Desde que apareció en la pantalla hasta que se entregó, si se sabe.
    pub waited: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub number: u32,
    pub name: String,
    pub size: (u32, u32),
    pub position: (i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    /// Esta pantalla no se puede enviar tal como está: girada o de un tamaño no
    /// admitido. Puede cambiar más adelante.
    Unsupported(String),
    /// El usuario no dio permiso.
    Denied,
    /// El sistema terminó la captura. Hace falta abrir otra.
    Ended(String),
    Failed(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(f, "pantalla no admitida: {reason}"),
            Self::Denied => write!(f, "no se dio permiso para compartir la pantalla"),
            Self::Ended(reason) => write!(f, "el sistema terminó la captura: {reason}"),
            Self::Failed(reason) => write!(f, "falló la captura: {reason}"),
        }
    }
}

impl std::error::Error for SourceError {}

impl From<VideoError> for SourceError {
    fn from(error: VideoError) -> Self {
        Self::Unsupported(error.to_string())
    }
}

/// Tamaño del video para una pantalla: recorta el píxel sobrante de los lados
/// impares y comprueba los límites.
pub fn video_size(width: usize, height: usize) -> Result<(usize, usize), VideoError> {
    let (width, height) = (width / 2 * 2, height / 2 * 2);
    check_size(width, height)?;
    Ok((width, height))
}

/// El tamaño de video más parecido al de una pantalla. Solo es más pequeño si los lados son
/// impares o no cabe en el límite, y entonces conserva la proporción.
pub fn closest_size((width, height): (usize, usize)) -> (usize, usize) {
    let (width, height) = (width.max(1), height.max(1));
    let (fit_width, fit_height) = if width <= MAX_WIDTH && height <= MAX_HEIGHT {
        (width, height)
    } else if width * MAX_HEIGHT > height * MAX_WIDTH {
        (MAX_WIDTH, height * MAX_WIDTH / width)
    } else {
        (width * MAX_HEIGHT / height, MAX_HEIGHT)
    };
    let side = |side: usize| side.max(MIN_SIDE) / 2 * 2;
    (side(fit_width), side(fit_height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorta_lados_impares() {
        assert_eq!(video_size(1367, 769), Ok((1366, 768)));
        assert_eq!(video_size(1920, 1200), Ok((1920, 1200)));
        assert_eq!(video_size(3841, 2161), Ok((3840, 2160)));
        assert!(video_size(5120, 1440).is_err());
        assert!(video_size(0, 0).is_err());
    }

    #[test]
    fn el_tamano_mas_parecido_siempre_se_puede_enviar() {
        for (screen, expected) in [
            ((1920, 1080), (1920, 1080)),
            ((1367, 769), (1366, 768)),
            ((1080, 1920), (1080, 1920)),
            ((5120, 1440), (3840, 1080)),
            ((2160, 3840), (1214, 2160)),
            ((0, 0), (64, 64)),
            ((65535, 1), (3840, 64)),
            ((65535, 65535), (2160, 2160)),
        ] {
            let size = closest_size(screen);
            assert_eq!(size, expected, "{screen:?}");
            assert!(check_size(size.0, size.1).is_ok());
        }
    }
}
