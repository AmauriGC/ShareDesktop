use std::{
    net::{SocketAddr, TcpStream},
    time::Instant,
};

use sharedesktop_security::{Code, Permission, Purpose, SecurityError, Store};
use sharedesktop_transport::{
    HANDSHAKE_TIMEOUT, PairingError, TlsTransport, TransportError, pair_with_host,
};

/// Se empareja con el host usando el código que muestra. Devuelve su nombre.
pub fn pair(
    addr: SocketAddr,
    store: &Store,
    code: &Code,
    name: &str,
) -> Result<String, PairingError> {
    let transport = open(addr, store, Purpose::Pairing)?;
    pair_with_host(transport, store, code, name, addr.to_string())
}

/// Conecta y comprueba que el host sea uno de los emparejados.
pub fn connect(addr: SocketAddr, store: &Store) -> Result<TlsTransport, TransportError> {
    let transport = open(addr, store, Purpose::Session)?;
    let peer = transport.peer();
    let address = addr.to_string();
    let Some(known) = store.find(peer, Permission::WeCanView).map_err(internal)? else {
        let previous = store
            .peers()
            .map_err(internal)?
            .into_iter()
            .find(|peer| peer.we_can_view && peer.address.as_deref() == Some(&*address));
        return Err(TransportError::Internal(match previous {
            Some(previous) => format!(
                "ATENCIÓN: en esa dirección ya no responde {:?} ({}), sino un equipo con otra \
                 identidad ({peer}). Puede ser otro equipo que recibió esa dirección, una \
                 reinstalación o alguien haciéndose pasar por él. No se conectó. Si sabes a qué \
                 se debe, empareja otra vez con --emparejar",
                previous.name, previous.fingerprint
            ),
            None => {
                "ese host no está emparejado con este equipo; usa --emparejar en los dos".into()
            }
        }));
    };
    if known.address.as_deref() != Some(&*address) {
        // Solo sirve para el aviso de arriba; sin ella se puede seguir.
        let _ = store.set_address(peer, &address);
    }
    Ok(transport)
}

fn open(addr: SocketAddr, store: &Store, purpose: Purpose) -> Result<TlsTransport, TransportError> {
    let stream = TcpStream::connect_timeout(&addr, HANDSHAKE_TIMEOUT).map_err(|error| {
        let hint = if addr.ip().is_loopback() {
            "Comprueba que el host esté abierto en este equipo"
        } else {
            "Comprueba que el host esté abierto con --red, que su cortafuegos lo permita en redes \
             privadas y que los dos equipos estén en la misma red. Algunas redes, como las de \
             invitados, aíslan a los equipos entre sí"
        };
        TransportError::Internal(format!("no se pudo conectar con el host: {error}. {hint}"))
    })?;
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    TlsTransport::connect(stream, store.identity(), purpose, deadline)
}

fn internal(error: SecurityError) -> TransportError {
    TransportError::Internal(error.to_string())
}
