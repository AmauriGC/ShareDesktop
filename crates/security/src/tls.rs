//! Configuración de TLS 1.3 con claves públicas directas (RFC 7250), sin
//! certificados ni autoridades.
//!
//! El saludo TLS demuestra que el otro equipo tiene la clave privada de la
//! identidad que presenta. Si esa identidad es de confianza se decide justo
//! después, con [`peer_fingerprint`], antes de leer ningún mensaje.

use std::sync::Arc;

use rustls::{
    CertificateError, ClientConfig, CommonState, DigitallySignedStruct, DistinguishedName, Error,
    ServerConfig, SignatureScheme,
    client::{
        AlwaysResolvesClientRawPublicKeys, Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{
        CryptoProvider, WebPkiSupportedAlgorithms, ring, verify_tls13_signature_with_raw_key,
    },
    pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
    server::{
        AlwaysResolvesServerRawPublicKeys, NoServerSessionStorage,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    version::TLS13,
};

use crate::{Fingerprint, Identity};

/// Para qué es una conexión. Va en el saludo TLS (ALPN), así que una de un tipo no
/// puede pasar al otro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Session,
    Pairing,
}

impl Purpose {
    pub fn alpn(self) -> &'static [u8] {
        match self {
            Self::Session => b"sharedesktop/3",
            Self::Pairing => b"sharedesktop-emparejar/1",
        }
    }
}

pub fn client_config(identity: &Identity, purpose: Purpose) -> Result<Arc<ClientConfig>, Error> {
    let (provider, verifier) = parts();
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(
            Arc::clone(&identity.key),
        )));
    config.alpn_protocols = vec![purpose.alpn().to_vec()];
    config.resumption = Resumption::disabled();
    config.enable_sni = false;
    Ok(Arc::new(config))
}

pub fn server_config(identity: &Identity, purpose: Purpose) -> Result<Arc<ServerConfig>, Error> {
    let (provider, verifier) = parts();
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])?
        .with_client_cert_verifier(verifier)
        .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
            Arc::clone(&identity.key),
        )));
    config.alpn_protocols = vec![purpose.alpn().to_vec()];
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

/// Nombre fijo que exige la API. No se envía ni identifica a nadie.
pub fn server_name() -> Result<ServerName<'static>, Error> {
    ServerName::try_from("sharedesktop.invalid").map_err(|error| Error::General(error.to_string()))
}

/// Identidad del otro equipo, ya demostrada. `None` antes de terminar el saludo.
pub fn peer_fingerprint(connection: &CommonState) -> Option<Fingerprint> {
    match connection.peer_certificates()? {
        [key] => Some(Fingerprint::of(key)),
        _ => None,
    }
}

fn parts() -> (Arc<CryptoProvider>, Arc<AnyIdentity>) {
    #[expect(
        deprecated,
        reason = "solo avisa de que ring no tiene intercambio poscuántico; ver docs/ARQUITECTURA.md"
    )]
    let provider = ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    (Arc::new(provider), Arc::new(AnyIdentity { algorithms }))
}

/// Acepta cualquier identidad, pero siempre comprueba que quien la presenta
/// tiene su clave privada.
#[derive(Debug)]
struct AnyIdentity {
    algorithms: WebPkiSupportedAlgorithms,
}

impl AnyIdentity {
    fn check(&self, intermediates: &[CertificateDer<'_>]) -> Result<(), Error> {
        if intermediates.is_empty() {
            Ok(())
        } else {
            Err(CertificateError::BadEncoding.into())
        }
    }

    fn verify(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(key.as_ref()),
            signature,
            &self.algorithms,
        )
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ServerCertVerifier for AnyIdentity {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(intermediates)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("solo se admite TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verify(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

impl ClientCertVerifier for AnyIdentity {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(intermediates)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("solo se admite TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        key: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verify(message, key, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}
