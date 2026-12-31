use std::net::{IpAddr, Ipv4Addr};

use sharedesktop_transport::{Interface, LocalNetwork};
use windows::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS},
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
            GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD,
            IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::{
        NetworkListManager::{
            INetworkConnection, INetworkListManager, NLM_NETWORK_CATEGORY_PUBLIC,
            NetworkListManager,
        },
        WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS},
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    },
};

/// Conexiones de red de Windows. No necesita permisos especiales.
pub struct WindowsNetwork;

impl LocalNetwork for WindowsNetwork {
    fn interfaces(&self) -> Result<Vec<Interface>, String> {
        Ok(adapters()?.into_iter().map(|(_, info)| info).collect())
    }

    fn is_public(&self, address: IpAddr) -> Option<bool> {
        let (id, _) = adapters()
            .ok()?
            .into_iter()
            .find(|(_, info)| IpAddr::V4(info.address) == address)?;
        // COM se inicia por hilo; en uno propio no afecta al resto del programa.
        std::thread::spawn(move || is_public(&id)).join().ok()?
    }
}

/// Conexiones activas con IPv4, cada una con su identificador `{GUID}`.
fn adapters() -> Result<Vec<(String, Interface)>, String> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    // Microsoft recomienda empezar con 15 KB. `u64` da la alineación necesaria.
    let mut buffer: Vec<u64> = vec![0; 15 * 1024 / 8];
    for _ in 0..3 {
        let mut size = u32::try_from(buffer.len() * 8).unwrap_or(u32::MAX);
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `first` apunta a `size` bytes escribibles y bien alineados, que
        // viven durante toda la llamada.
        let status = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET.0),
                flags,
                None,
                Some(first),
                &raw mut size,
            )
        };
        if status == ERROR_SUCCESS.0 {
            return Ok(read_adapters(&buffer));
        }
        if status == ERROR_NO_DATA.0 {
            return Ok(Vec::new());
        }
        if status != ERROR_BUFFER_OVERFLOW.0 {
            return Err(format!(
                "no se pudieron consultar las redes: error {status}"
            ));
        }
        buffer = vec![0; (size as usize).div_ceil(8)];
    }
    Err("no se pudieron consultar las redes: cambian sin parar".into())
}

/// `buffer` debe haberlo llenado `GetAdaptersAddresses` con éxito.
fn read_adapters(buffer: &[u64]) -> Vec<(String, Interface)> {
    let mut found = Vec::new();
    let mut next = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    // SAFETY: Windows deja una lista enlazada dentro de `buffer`, que sigue vivo, y
    // la termina con un puntero nulo.
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        if adapter.OperStatus != IfOperStatusUp {
            continue;
        }
        // SAFETY: es un texto terminado en cero, dentro del mismo búfer.
        let id = unsafe { adapter.AdapterName.to_string() }.unwrap_or_default();
        // SAFETY: es un texto terminado en cero, dentro del mismo búfer.
        let name = unsafe { adapter.FriendlyName.to_string() }.unwrap_or_default();
        let mut unicast = adapter.FirstUnicastAddress;
        // SAFETY: otra lista enlazada dentro del mismo búfer, terminada en nulo.
        while let Some(entry) = unsafe { unicast.as_ref() } {
            unicast = entry.Next;
            let Some(address) = ipv4(&entry.Address) else {
                continue;
            };
            found.push((
                id.clone(),
                Interface {
                    name: name.clone(),
                    address,
                    physical: [IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211]
                        .contains(&adapter.IfType),
                    gateway: !adapter.FirstGatewayAddress.is_null(),
                    metric: adapter.Ipv4Metric,
                },
            ));
        }
    }
    found
}

fn ipv4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let size = usize::try_from(address.iSockaddrLength).ok()?;
    if size < size_of::<SOCKADDR_IN>() {
        return None;
    }
    // SAFETY: apunta a `size` bytes dentro del búfer de Windows, y todo SOCKADDR
    // empieza por la familia, que se comprueba antes de usar el resto.
    let address = unsafe { address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() }?;
    if address.sin_family != AF_INET {
        return None;
    }
    // SAFETY: las variantes de esta unión son los mismos 4 bytes sin restricciones.
    let bits = unsafe { address.sin_addr.S_un.S_addr };
    Some(Ipv4Addr::from(bits.to_ne_bytes()))
}

fn is_public(id: &str) -> Option<bool> {
    // SAFETY: sin parámetros especiales; se compensa con `CoUninitialize`.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .ok()?;
    let result = category_is_public(id);
    // SAFETY: COM se inició en este hilo y ya no queda ningún objeto suyo.
    unsafe { CoUninitialize() };
    result
}

fn category_is_public(id: &str) -> Option<bool> {
    // SAFETY: COM está iniciado en este hilo.
    let manager: INetworkListManager =
        unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }.ok()?;
    // SAFETY: `manager` es un objeto COM válido.
    let connections = unsafe { manager.GetNetworkConnections() }.ok()?;
    loop {
        let mut next: [Option<INetworkConnection>; 1] = [None];
        // SAFETY: escribe como mucho un elemento en `next`.
        unsafe { connections.Next(&mut next, None) }.ok()?;
        let [Some(connection)] = next else {
            return None;
        };
        // SAFETY: `connection` es un objeto COM válido.
        let adapter = unsafe { connection.GetAdapterId() }.ok()?;
        if !format!("{{{adapter:?}}}").eq_ignore_ascii_case(id) {
            continue;
        }
        // SAFETY: `connection` es un objeto COM válido.
        let network = unsafe { connection.GetNetwork() }.ok()?;
        // SAFETY: `network` es un objeto COM válido.
        let category = unsafe { network.GetCategory() }.ok()?;
        return Some(category == NLM_NETWORK_CATEGORY_PUBLIC);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No muestra direcciones: el registro del CI es público.
    #[test]
    fn consulta_las_redes_de_este_equipo() {
        let interfaces = WindowsNetwork.interfaces().unwrap();
        let loopback = interfaces
            .iter()
            .find(|interface| interface.address.is_loopback())
            .expect("siempre existe 127.0.0.1");
        assert!(!loopback.physical && !loopback.gateway);
        assert_eq!(
            WindowsNetwork.is_public(Ipv4Addr::new(192, 0, 2, 1).into()),
            None
        );
    }
}
