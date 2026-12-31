//! Emparejamiento con un código corto.
//!
//! SPAKE2 convierte el código en una clave sin revelarlo: quien participa en un
//! intento solo puede probar un código. Después, cada lado demuestra que tiene la
//! clave con un HMAC sobre las dos identidades y un valor único de la conexión
//! TLS. Un intermediario tendría dos conexiones distintas y no coincidiría.

use std::{
    fmt,
    time::{Duration, Instant},
};

use aws_lc_rs::{
    hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};
use spake2::{Ed25519Group, Identity as SpakeIdentity, Password, Spake2};
use zeroize::Zeroizing;

use crate::{Fingerprint, SecurityError};

pub const CODE_LIFETIME: Duration = Duration::from_secs(120);
pub const ATTEMPTS: u32 = 3;

const DIGITS: usize = 6;
const CODES: u32 = 1_000_000;
const SALT: &[u8] = b"sharedesktop-emparejar/1";

/// Código de 6 dígitos. No se puede imprimir por accidente y se borra al soltarse.
#[derive(Clone)]
pub struct Code(Zeroizing<String>);

impl Code {
    pub fn generate() -> Result<Self, SecurityError> {
        // Se descarta lo que no completa un múltiplo de un millón: si no, unos
        // códigos saldrían más que otros.
        const LIMIT: u32 = u32::MAX - u32::MAX % CODES;
        let random = SystemRandom::new();
        loop {
            let mut bytes = Zeroizing::new([0; 4]);
            random
                .fill(&mut *bytes)
                .map_err(|_| SecurityError::Crypto)?;
            let value = u32::from_be_bytes(*bytes);
            if value < LIMIT {
                return Ok(Self(Zeroizing::new(format!("{:06}", value % CODES))));
            }
        }
    }

    /// Acepta espacios y guiones entre los dígitos.
    pub fn parse(text: &str) -> Result<Self, SecurityError> {
        // Con la capacidad justa, la cadena no deja copias al crecer.
        let mut digits = Zeroizing::new(String::with_capacity(DIGITS));
        for letter in text.chars() {
            match letter {
                '0'..='9' if digits.len() < DIGITS => digits.push(letter),
                letter if letter == '-' || letter.is_whitespace() => {}
                _ => return Err(SecurityError::InvalidCode),
            }
        }
        if digits.len() != DIGITS {
            return Err(SecurityError::InvalidCode);
        }
        Ok(Self(digits))
    }

    /// Para mostrarlo en la pantalla del host, y nada más.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code(oculto)")
    }
}

/// Código vigente en el host, con sus límites.
#[derive(Debug)]
pub struct Offer {
    code: Option<Code>,
    expires: Instant,
    attempts_left: u32,
}

impl Offer {
    pub fn new(code: Code, now: Instant) -> Self {
        Self {
            code: Some(code),
            expires: now + CODE_LIFETIME,
            attempts_left: ATTEMPTS,
        }
    }

    /// Gasta un intento. Se llama antes de responder al otro equipo: si se gastara
    /// al fallar, bastaría con cortar la conexión para probar sin límite.
    pub fn begin_attempt(&mut self, now: Instant) -> Option<Code> {
        if now >= self.expires || self.attempts_left == 0 {
            self.code = None;
        }
        let code = self.code.clone()?;
        self.attempts_left -= 1;
        Some(code)
    }

    /// Anula el código tras un acierto. `false` si ya no valía: caducó o lo usó
    /// otro equipo a la vez.
    pub fn complete(&mut self, now: Instant) -> bool {
        self.code.take().is_some() && now < self.expires
    }

    pub fn attempts_left(&self) -> u32 {
        self.attempts_left
    }

    /// Ya no se puede empezar otro intento.
    pub fn is_spent(&self) -> bool {
        self.code.is_none() || self.attempts_left == 0
    }

    pub fn expires(&self) -> Instant {
        self.expires
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Host,
    Receiver,
}

/// Lo que los dos equipos ven igual si no hay nadie en medio.
#[derive(Debug, Clone, Copy)]
pub struct PairingContext {
    pub host: Fingerprint,
    pub receiver: Fingerprint,
    /// Valor único de la conexión TLS, `tls-exporter` del RFC 9266.
    pub channel: [u8; 32],
}

/// Intercambio SPAKE2 a la espera del mensaje del otro equipo.
pub struct Exchange {
    state: Spake2<Ed25519Group>,
    side: Side,
    context: PairingContext,
}

impl Exchange {
    /// Devuelve también el mensaje que hay que enviar.
    pub fn start(side: Side, code: &Code, context: PairingContext) -> (Self, Vec<u8>) {
        let password = Password::new(code.0.as_bytes());
        let receiver = SpakeIdentity::new(context.receiver.as_bytes());
        let host = SpakeIdentity::new(context.host.as_bytes());
        let (state, message) = match side {
            Side::Receiver => Spake2::start_a(&password, &receiver, &host),
            Side::Host => Spake2::start_b(&password, &receiver, &host),
        };
        let exchange = Self {
            state,
            side,
            context,
        };
        (exchange, message)
    }

    /// Termina con el mensaje recibido. Que funcione no significa que el código
    /// coincida: eso solo lo dice [`Confirmation::verify`].
    pub fn finish(self, message: &[u8]) -> Result<Confirmation, SecurityError> {
        let secret = Zeroizing::new(
            self.state
                .finish(message)
                .map_err(|_| SecurityError::InvalidExchange)?,
        );
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, SALT).extract(&secret);
        let key = |side: Side| {
            let label: &[u8] = match side {
                Side::Host => b"confirma el host",
                Side::Receiver => b"confirma el receptor",
            };
            prk.expand(&[label], hmac::HMAC_SHA256)
                .map(hmac::Key::from)
                .map_err(|_| SecurityError::Crypto)
        };
        let (ours, theirs) = match self.side {
            Side::Host => (key(Side::Host)?, key(Side::Receiver)?),
            Side::Receiver => (key(Side::Receiver)?, key(Side::Host)?),
        };
        let mut transcript = [0; 96];
        transcript[..32].copy_from_slice(self.context.host.as_bytes());
        transcript[32..64].copy_from_slice(self.context.receiver.as_bytes());
        transcript[64..].copy_from_slice(&self.context.channel);
        Ok(Confirmation {
            ours,
            theirs,
            transcript,
        })
    }
}

/// Pruebas de que los dos conocen el código. Cada lado usa una clave distinta,
/// así que devolver la recibida no sirve.
pub struct Confirmation {
    ours: hmac::Key,
    theirs: hmac::Key,
    transcript: [u8; 96],
}

impl Confirmation {
    pub fn ours(&self) -> [u8; 32] {
        let mut bytes = [0; 32];
        bytes.copy_from_slice(hmac::sign(&self.ours, &self.transcript).as_ref());
        bytes
    }

    /// Comparación en tiempo constante.
    #[must_use]
    pub fn verify(&self, theirs: &[u8; 32]) -> bool {
        hmac::verify(&self.theirs, &self.transcript, theirs).is_ok()
    }
}
