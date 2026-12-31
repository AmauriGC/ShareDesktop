//! Único sitio donde el host elige según el sistema operativo.

use sharedesktop_transport::LocalNetwork;
use sharedesktop_video::{EncoderSettings, ScreenCapture, SourceError, VideoError};

use crate::encoder::Hardware;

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
