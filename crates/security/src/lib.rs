//! Identidad de este equipo, equipos conocidos y emparejamiento.
//!
//! La criptografía es de crates conocidos: `aws-lc-rs`, `rustls` y `spake2`.

mod error;
mod identity;
mod known;
mod pairing;
mod store;
mod tls;

pub use error::SecurityError;
pub use identity::{Fingerprint, Identity};
pub use known::{Peer, Permission};
pub use pairing::{
    ATTEMPTS, CODE_LIFETIME, Code, Confirmation, Exchange, Offer, PairingContext, Side,
};
pub use store::{Capture, Store, computer_name, data_dir};
pub use tls::{Purpose, client_config, peer_fingerprint, server_config, server_name};
