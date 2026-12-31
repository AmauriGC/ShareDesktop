use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub const DEFAULT_PORT: u16 = 7420;

/// Conexión de red de este equipo, con una dirección IPv4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// Nombre que le da el sistema, como "Wi-Fi".
    pub name: String,
    pub address: Ipv4Addr,
    /// Es Wi-Fi o cable, no una VPN ni una red virtual.
    pub physical: bool,
    /// Tiene puerta de enlace: por ella se sale a la red.
    pub gateway: bool,
    /// Preferencia del sistema. Gana la menor.
    pub metric: u32,
}

/// Lo que hay que preguntar a cada sistema operativo.
pub trait LocalNetwork {
    fn interfaces(&self) -> Result<Vec<Interface>, String>;

    /// Si el sistema trata esa red como pública. `None` si no se sabe.
    fn is_public(&self, address: IpAddr) -> Option<bool>;
}

/// Elige la conexión principal: física, con puerta de enlace y dirección privada.
/// Ante la duda no elige ninguna, para no abrir el puerto en una VPN.
pub fn choose_interface(interfaces: &[Interface]) -> Option<&Interface> {
    interfaces
        .iter()
        .filter(|interface| {
            interface.physical && interface.gateway && interface.address.is_private()
        })
        .min_by_key(|interface| interface.metric)
}

/// Direcciones con las que se puede hablar: este equipo y su red local. Deja fuera
/// `100.64.0.0/10`, que usan los proveedores de Internet y algunas VPN.
pub fn is_allowed(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(address) => {
            address.is_loopback() || address.is_private() || address.is_link_local()
        }
        IpAddr::V6(address) => {
            address.is_loopback() || address.is_unicast_link_local() || address.is_unique_local()
        }
    }
}

/// Interpreta una dirección local, con o sin puerto.
pub fn parse_address(text: &str) -> Result<SocketAddr, String> {
    let address = text
        .parse()
        .or_else(|_| {
            text.parse()
                .map(|ip: IpAddr| SocketAddr::new(ip, DEFAULT_PORT))
        })
        // IPv6 de enlace local con su interfaz: fe80::1%12.
        .or_else(|_| format!("[{text}]:{DEFAULT_PORT}").parse())
        .map_err(|_| format!("{text:?} no es una dirección como 192.168.0.10"))?;
    if !is_allowed(address.ip()) {
        return Err("esa dirección no es de la red local; no se admiten las públicas".into());
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(
        name: &str,
        address: &str,
        physical: bool,
        gateway: bool,
        metric: u32,
    ) -> Interface {
        Interface {
            name: name.into(),
            address: address.parse().unwrap(),
            physical,
            gateway,
            metric,
        }
    }

    #[test]
    fn elige_el_wifi_y_no_la_vpn() {
        let wifi = interface("Wi-Fi", "192.168.0.10", true, true, 50);
        let others = [
            interface("Tailscale", "100.101.102.103", false, false, 5),
            interface("Otra VPN", "10.8.0.2", false, true, 1),
            interface("vEthernet", "172.20.0.1", true, false, 15),
            interface("Módem", "203.0.113.9", true, true, 10),
            interface("Sin DHCP", "169.254.3.4", true, true, 1),
        ];
        assert_eq!(choose_interface(&others), None);
        for position in 0..=others.len() {
            let mut all = others.to_vec();
            all.insert(position, wifi.clone());
            assert_eq!(choose_interface(&all), Some(&wifi));
        }
        // Con cable y Wi-Fi a la vez decide la preferencia del sistema.
        let cable = interface("Ethernet", "192.168.0.11", true, true, 25);
        assert_eq!(choose_interface(&[wifi, cable.clone()]), Some(&cable));
    }

    #[test]
    fn solo_direcciones_locales() {
        for good in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.1.1",
            "::1",
            "fe80::1",
            "fd12::1",
            "::ffff:192.168.1.1",
        ] {
            assert!(is_allowed(good.parse().unwrap()), "{good}");
        }
        for bad in [
            "8.8.8.8",
            "172.15.0.1",
            "172.32.0.1",
            "192.169.0.1",
            "100.64.0.1",
            "100.127.1.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::",
            "2001:db8::1",
            "2800::1",
            "::ffff:8.8.8.8",
        ] {
            assert!(!is_allowed(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn direcciones_con_y_sin_puerto() {
        for (text, expected) in [
            ("192.168.0.10", "192.168.0.10:7420"),
            ("192.168.0.10:9000", "192.168.0.10:9000"),
            ("::1", "[::1]:7420"),
            ("[fd12::1]:9000", "[fd12::1]:9000"),
            ("fe80::1%12", "[fe80::1%12]:7420"),
        ] {
            assert_eq!(parse_address(text), Ok(expected.parse().unwrap()));
        }
        for bad in [
            "",
            "laptop",
            "192.168.0",
            "8.8.8.8",
            "100.100.1.1:7420",
            "0.0.0.0",
        ] {
            assert!(parse_address(bad).is_err(), "{bad}");
        }
    }
}
