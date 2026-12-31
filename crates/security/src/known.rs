use serde::{Deserialize, Serialize};

use crate::Fingerprint;

const FILE_VERSION: u32 = 1;

/// Un equipo emparejado. Los dos permisos son independientes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub fingerprint: Fingerprint,
    pub name: String,
    /// Última dirección, solo de los equipos cuya pantalla se ve desde aquí.
    pub address: Option<String>,
    /// Segundos desde 1970.
    pub paired_at: u64,
    /// Puede ver la pantalla de este equipo.
    pub can_view_us: bool,
    /// Este equipo puede ver su pantalla.
    pub we_can_view: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    CanViewUs,
    WeCanView,
}

impl Peer {
    pub fn allows(&self, permission: Permission) -> bool {
        match permission {
            Permission::CanViewUs => self.can_view_us,
            Permission::WeCanView => self.we_can_view,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(rename = "equipos")]
    peers: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    #[serde(rename = "huella")]
    fingerprint: String,
    #[serde(rename = "nombre")]
    name: String,
    #[serde(rename = "direccion")]
    address: Option<String>,
    #[serde(rename = "emparejado")]
    paired_at: u64,
    #[serde(rename = "puede_ver_mi_pantalla")]
    can_view_us: bool,
    #[serde(rename = "puedo_ver_su_pantalla")]
    we_can_view: bool,
}

pub enum ParseError {
    Damaged,
    Newer,
}

pub fn parse(json: &[u8]) -> Result<Vec<Peer>, ParseError> {
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    let Version { version } = serde_json::from_slice(json).map_err(|_| ParseError::Damaged)?;
    if version > FILE_VERSION {
        return Err(ParseError::Newer);
    }
    let file: File = serde_json::from_slice(json).map_err(|_| ParseError::Damaged)?;
    file.peers
        .into_iter()
        .map(|entry| {
            Some(Peer {
                fingerprint: Fingerprint::from_hex(&entry.fingerprint)?,
                name: entry.name,
                address: entry.address,
                paired_at: entry.paired_at,
                can_view_us: entry.can_view_us,
                we_can_view: entry.we_can_view,
            })
        })
        .collect::<Option<_>>()
        .ok_or(ParseError::Damaged)
}

pub fn to_json(peers: &[Peer]) -> Option<Vec<u8>> {
    let peers = peers
        .iter()
        .map(|peer| Entry {
            fingerprint: peer.fingerprint.to_hex(),
            name: peer.name.clone(),
            address: peer.address.clone(),
            paired_at: peer.paired_at,
            can_view_us: peer.can_view_us,
            we_can_view: peer.we_can_view,
        })
        .collect();
    serde_json::to_vec_pretty(&File {
        version: FILE_VERSION,
        peers,
    })
    .ok()
}
