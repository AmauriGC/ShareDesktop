//! Único sitio donde el host elige según el sistema operativo.

use sharedesktop_control::Reporter;
use sharedesktop_security::{Capture, Store};
use sharedesktop_transport::LocalNetwork;
use sharedesktop_video::{EncoderSettings, ScreenCapture, SourceError, VideoError};

use crate::encoder::Hardware;

/// Dónde recordar el permiso para capturar.
pub struct Memory {
    pub store: Store,
    /// A quién avisar si no se puede.
    pub reporter: Reporter,
    pub what: Capture,
}

/// Con `remember`, el sistema que pide permiso no vuelve a preguntar.
#[cfg(windows)]
pub fn screen_capture(_: Option<Memory>) -> Result<Box<dyn ScreenCapture>, SourceError> {
    Ok(Box::new(
        sharedesktop_platform_windows::WindowsCapture::new(),
    ))
}

#[cfg(target_os = "linux")]
pub fn screen_capture(remember: Option<Memory>) -> Result<Box<dyn ScreenCapture>, SourceError> {
    use sharedesktop_platform_linux::{LinuxCapture, Remember};

    struct Saved(Memory);

    impl Saved {
        /// El permiso no sale en el aviso.
        fn check<T>(&self, result: Result<T, sharedesktop_security::SecurityError>) -> Option<T> {
            result
                .map_err(|error| {
                    let text = format!("No se pudo recordar el permiso: {error}");
                    self.0.reporter.warn(&text);
                })
                .ok()
        }
    }

    impl Remember for Saved {
        fn take(&mut self) -> Option<String> {
            let token = self.check(self.0.store.take_capture_permission(self.0.what))??;
            Some(token.as_str().to_owned())
        }

        fn save(&mut self, token: &str) {
            self.check(self.0.store.save_capture_permission(self.0.what, token));
        }
    }

    Ok(Box::new(LinuxCapture::new(remember.map(|memory| {
        Box::new(Saved(memory)) as Box<dyn Remember>
    }))))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn screen_capture(_: Option<Memory>) -> Result<Box<dyn ScreenCapture>, SourceError> {
    Err(SourceError::Failed(
        "todavía no está disponible en este sistema".into(),
    ))
}

#[cfg(windows)]
pub fn hardware_encoder(settings: &EncoderSettings) -> Result<Hardware, VideoError> {
    let encoder = sharedesktop_platform_windows::HardwareEncoder::new(settings)?;
    let name = format!("GPU ({})", encoder.name());
    Ok((Box::new(encoder), name))
}

#[cfg(not(windows))]
pub fn hardware_encoder(_: &EncoderSettings) -> Result<Hardware, VideoError> {
    Err(VideoError::Codec(
        "todavía no está disponible en este sistema".into(),
    ))
}

#[cfg(windows)]
pub fn local_network() -> Box<dyn LocalNetwork> {
    Box::new(sharedesktop_platform_windows::WindowsNetwork)
}

#[cfg(not(windows))]
pub fn local_network() -> Box<dyn LocalNetwork> {
    Box::new(DefaultRoute)
}

/// Usa la dirección con la que el sistema saldría a Internet. No distingue una
/// VPN que se haya puesto como salida principal; por eso se muestra la elegida.
#[cfg(not(windows))]
struct DefaultRoute;

#[cfg(not(windows))]
impl LocalNetwork for DefaultRoute {
    fn interfaces(&self) -> Result<Vec<sharedesktop_transport::Interface>, String> {
        use std::net::{IpAddr, Ipv4Addr, UdpSocket};
        // Conectar un socket UDP solo consulta la ruta: no envía nada. La
        // dirección es de las reservadas para documentación.
        let address = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|socket| {
                socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
                socket.local_addr()
            })
            .map_err(|error| format!("no se pudo consultar la red: {error}"))?;
        let IpAddr::V4(address) = address.ip() else {
            return Ok(Vec::new());
        };
        Ok(vec![sharedesktop_transport::Interface {
            name: "conexión principal".into(),
            address,
            physical: true,
            gateway: true,
            metric: 0,
        }])
    }

    fn is_public(&self, _: std::net::IpAddr) -> Option<bool> {
        None
    }
}
