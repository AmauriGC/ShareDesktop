use crate::ProtocolError;

pub const MAX_CAPABILITIES: usize = 64;
pub const MAX_CAPABILITY_LEN: usize = 32;

/// La anuncia el host cuando envía la imagen de prueba y no una pantalla. Un receptor
/// que no la conoce la ignora.
pub const TEST_IMAGE: &str = "imagen-de-prueba";

/// Funciones que anuncian los dos equipos. Las que solo conoce el otro se
/// ignoran: así un equipo sin actualizar sigue funcionando.
pub fn shared_capabilities(ours: &[&'static str], theirs: &[String]) -> Vec<&'static str> {
    ours.iter()
        .copied()
        .filter(|name| theirs.iter().any(|other| other == name))
        .collect()
}

pub(crate) fn check(capabilities: &[String]) -> Result<(), ProtocolError> {
    if capabilities.len() > MAX_CAPABILITIES
        || capabilities
            .iter()
            .any(|name| name.is_empty() || name.len() > MAX_CAPABILITY_LEN)
    {
        return Err(ProtocolError::InvalidField("capacidades"));
    }
    Ok(())
}
