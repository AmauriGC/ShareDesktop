use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use sharedesktop_transport::{DEFAULT_PORT, LocalNetwork, choose_interface};

/// Dónde escucha el host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    ThisComputer,
    /// La conexión principal, Wi-Fi o cable.
    LocalNetwork,
    Address(SocketAddr),
}

/// Dirección elegida y lo que conviene decirle al usuario.
#[derive(Debug, PartialEq, Eq)]
pub struct Listen {
    pub addr: SocketAddr,
    pub notes: Vec<String>,
}

const PUBLIC_NETWORK: &str = "Aviso: Windows trata esta red como pública, así que el cortafuegos \
     bloqueará a los demás equipos. Si es tu casa, márcala como privada en Configuración > Red e \
     Internet > Propiedades de la conexión";
const FIREWALL: &str = "Si Windows pregunta por el cortafuegos, permite solo las redes privadas. Si \
     lo cancelas, crea reglas de bloqueo y no vuelve a preguntar hasta que las borres";

/// Nunca elige todas las direcciones a la vez: solo la que se va a mostrar.
pub fn choose_address(reach: Reach, network: &dyn LocalNetwork) -> Result<Listen, String> {
    let (addr, mut notes) = match reach {
        Reach::ThisComputer => {
            let addr = (IpAddr::V4(Ipv4Addr::LOCALHOST), DEFAULT_PORT).into();
            return Ok(Listen {
                addr,
                notes: Vec::new(),
            });
        }
        Reach::Address(addr) => (addr, Vec::new()),
        Reach::LocalNetwork => {
            let interfaces = network.interfaces()?;
            let Some(chosen) = choose_interface(&interfaces) else {
                let mut message = "no se encontró una conexión Wi-Fi o de cable con una dirección \
                     privada. Indica la dirección con --red DIRECCIÓN"
                    .to_string();
                for interface in &interfaces {
                    message += &format!("\n  {}: {}", interface.name, interface.address);
                }
                return Err(message);
            };
            let addr = (IpAddr::V4(chosen.address), DEFAULT_PORT).into();
            (addr, vec![format!("Red elegida: {}", chosen.name)])
        }
    };
    if !addr.ip().is_loopback() {
        if network.is_public(addr.ip()) == Some(true) {
            notes.push(PUBLIC_NETWORK.into());
        }
        if cfg!(windows) {
            notes.push(FIREWALL.into());
        }
    }
    Ok(Listen { addr, notes })
}

#[cfg(test)]
mod tests {
    use sharedesktop_transport::Interface;

    use super::*;

    struct Fake {
        interfaces: Vec<Interface>,
        public: Option<bool>,
    }

    impl LocalNetwork for Fake {
        fn interfaces(&self) -> Result<Vec<Interface>, String> {
            Ok(self.interfaces.clone())
        }

        fn is_public(&self, _: IpAddr) -> Option<bool> {
            self.public
        }
    }

    fn interface(name: &str, address: [u8; 4], physical: bool) -> Interface {
        Interface {
            name: name.into(),
            address: address.into(),
            physical,
            gateway: physical,
            metric: 10,
        }
    }

    #[test]
    fn por_defecto_solo_este_equipo() {
        let network = Fake {
            interfaces: vec![interface("Wi-Fi", [192, 168, 0, 10], true)],
            public: Some(true),
        };
        let listen = choose_address(Reach::ThisComputer, &network).unwrap();
        assert!(listen.addr.ip().is_loopback());
        assert!(listen.notes.is_empty());
    }

    #[test]
    fn la_red_local_es_el_wifi_y_se_dice_cual() {
        let vpn = interface("Tailscale", [100, 100, 1, 2], false);
        let mut network = Fake {
            interfaces: vec![vpn, interface("Wi-Fi", [192, 168, 0, 10], true)],
            public: Some(false),
        };
        let listen = choose_address(Reach::LocalNetwork, &network).unwrap();
        assert_eq!(listen.addr, "192.168.0.10:7420".parse().unwrap());
        assert!(listen.notes[0].contains("Wi-Fi"));
        assert!(!listen.notes.contains(&PUBLIC_NETWORK.to_string()));

        network.public = Some(true);
        let listen = choose_address(Reach::LocalNetwork, &network).unwrap();
        assert!(listen.notes.contains(&PUBLIC_NETWORK.to_string()));

        // Solo con la VPN no se elige nada, pero se dice qué hay.
        network.interfaces.pop();
        let error = choose_address(Reach::LocalNetwork, &network).unwrap_err();
        assert!(error.contains("Tailscale"));
    }
}
