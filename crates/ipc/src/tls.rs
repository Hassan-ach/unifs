//! TLS configuration for the IPC WebSocket server.
//!
//! The daemon presents an embedded self-signed certificate so the auth token
//! and command payloads are not sent in cleartext over the local socket.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::Once;

use rustls::crypto::ring;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::ServerConfig;
use rustls::ClientConfig;
use rustls::RootCertStore;
use rustls_pemfile::{certs, ec_private_keys};

use crate::error::IpcdError;

static CRYPTO_PROVIDER_INSTALLED: Once = Once::new();

fn ensure_crypto_provider() {
    CRYPTO_PROVIDER_INSTALLED.call_once(|| {
        let _ = CryptoProvider::install_default(ring::default_provider());
    });
}

// Self-signed certificate for localhost, used to encrypt IPC traffic.
const SERVER_CERT_PEM: &str = r#"-----BEGIN CERTIFICATE-----
MIIBlzCCAT2gAwIBAgIUDgfinhsfz0+SlqeeHpdk9zVDzNkwCgYIKoZIzj0EAwIw
FDESMBAGA1UEAwwJbG9jYWxob3N0MB4XDTI2MTIxNDIwMTc0OFoXDTM2MTIxMTIw
MTc0OFowFDESMBAGA1UEAwwJbG9jYWxob3N0MFkwEwYHKoZIzj0CAQYIKoZIzj0D
AQcDQgAE7EOocIMewyZDDDfy7jIcNk5+Iu3GXZfU99pBsLK/QwnlZsK446i+xoHX
FiyHRAK3IQuqXhvcURRHrcbTntCvpaNtMGswHQYDVR0OBBYEFJbd2xEWNN53Fb8D
9pKNPW43k+GbMAwGA1UdEwEB/wQCMAAwCwYDVR0PBAQDAgWgMBMGA1UdJQQMMAoG
CCsGAQUFBwMBMBoGA1UdEQQTMBGCCWxvY2FsaG9zdIcEfwAAATAKBggqhkjOPQQD
AgNIADBFAiBeuOlGSf3J/6A8lfzqz2uKatJ/pMBuH6JKoBmETrQmIgIhAJbev+SD
qgvA0E3ACX14ZJWonGGQiGOWZ7GZzLGG9Pbs
-----END CERTIFICATE-----"#;

const SERVER_KEY_PEM: &str = r#"-----BEGIN EC PRIVATE KEY-----
MHcCAQEEIP2PiAvNUVZIQIxzsjm3sHGAiM/oWeeslVVwEbCgVwa/oAoGCCqGSM49
AwEHoUQDQgAE7EOocIMewyZDDDfy7jIcNk5+Iu3GXZfU99pBsLK/QwnlZsK446i+
xoHXFiyHRAK3IQuqXhvcURRHrcbTntCvpQ==
-----END EC PRIVATE KEY-----"#;

#[allow(clippy::result_large_err)]
pub fn server_config() -> Result<Arc<ServerConfig>, IpcdError> {
    ensure_crypto_provider();
    let cert_pem = SERVER_CERT_PEM.as_bytes();
    let key_pem = SERVER_KEY_PEM.as_bytes();

    let certs: Vec<CertificateDer<'static>> = certs(&mut Cursor::new(cert_pem))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| IpcdError::Tls(format!("invalid server certificate: {e}")))?;
    if certs.is_empty() {
        return Err(IpcdError::Tls("server certificate is empty".to_owned()));
    }

    let mut keys: Vec<PrivateKeyDer<'static>> = ec_private_keys(&mut Cursor::new(key_pem))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| IpcdError::Tls(format!("invalid server key: {e}")))?
        .into_iter()
        .map(PrivateKeyDer::from)
        .collect();
    if keys.is_empty() {
        return Err(IpcdError::Tls("server private key is empty".to_owned()));
    }

    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, keys.remove(0))
        .map_err(|e| IpcdError::Tls(format!("invalid TLS config: {e}")))?;

    Ok(Arc::new(config))
}

/// Client configuration that trusts the embedded server certificate, used by
/// local IPC clients connecting over `wss://`.
#[allow(clippy::result_large_err)]
pub fn client_config() -> Result<Arc<ClientConfig>, IpcdError> {
    ensure_crypto_provider();
    let cert_pem = SERVER_CERT_PEM.as_bytes();
    let certs: Vec<CertificateDer<'static>> = certs(&mut Cursor::new(cert_pem))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| IpcdError::Tls(format!("invalid server certificate: {e}")))?;

    let mut root_store = RootCertStore::empty();
    for cert in certs {
        root_store.add(cert).map_err(|e| IpcdError::Tls(format!("invalid trust anchor: {e}")))?;
    }

    let config = ClientConfig::builder().with_root_certificates(root_store).with_no_client_auth();

    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_config_builds_a_valid_tls_server_config() {
        let config = server_config().expect("server config builds");
        assert!(Arc::strong_count(&config) >= 1);
    }

    #[test]
    fn client_config_builds_a_valid_tls_client_config() {
        let config = client_config().expect("client config builds");
        assert!(Arc::strong_count(&config) >= 1);
    }
}
