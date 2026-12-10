//! The relay's TLS certificate, when it has no domain: self-signed, made once and kept in `tls/` in its folder. Its
//! fingerprint (the SHA-256 of the certificate as it's sent, its DER) goes in each pass, and Limoniter checks the
//! certificate it's given against that instead of asking the web's authorities: pinning. [`PinnedVerifier`] is
//! that check, for Limoniter's side (its HTTPS client and iroh's) as much as for the tests here.

use crate::util;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CERT_FILE: &str = "tls/self-signed-cert.pem";
pub const KEY_FILE: &str = "tls/self-signed-key.pem";

/// The TLS the relay and Limoniter use: ring's, as the rest of Limoniter's TLS is.
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A certificate and its private key, as DER.
pub struct SelfSigned {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
}

impl SelfSigned {
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.cert)
    }

    /// The TLS settings for serving with this certificate.
    pub fn server_config(&self) -> Result<rustls::ServerConfig, String> {
        let key = PrivateKeyDer::try_from(self.key.clone()).map_err(|e| format!("The certificate's key can't be used: {e}"))?;
        rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(self.cert.clone())], key)
            .map_err(|e| format!("The certificate can't be used: {e}"))
    }
}

/// The SHA-256 of a certificate's DER, in lowercase hex, as it goes in a pass.
pub fn fingerprint(der: &[u8]) -> String {
    util::sha256_hex(der)
}

/// A fingerprint as people read it: pairs of capital hex digits between colons, as browsers show it.
pub fn fingerprint_for_people(fp: &str) -> String {
    fp.to_ascii_uppercase().as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(":")
}

/// The kept self-signed certificate, made if there isn't one yet (for the names given, and "localhost").
pub fn load_or_make(data: &Path, names: &[String]) -> Result<SelfSigned, String> {
    let (cert_path, key_path) = (data.join(CERT_FILE), data.join(KEY_FILE));
    if cert_path.exists() && key_path.exists() {
        return load(&cert_path, &key_path);
    }
    let made = make(names)?;
    if let Some(dir) = cert_path.parent() {
        util::make_folder(dir, true).map_err(|e| format!("The certificate's folder {} couldn't be made: {e}", dir.display()))?;
    }
    let cert_pem = pem("CERTIFICATE", &made.cert);
    let key_pem = pem("PRIVATE KEY", &made.key);
    util::write_atomic(&key_path, key_pem.as_bytes(), true).map_err(|e| format!("The certificate's key couldn't be saved: {e}"))?;
    util::write_atomic(&cert_path, cert_pem.as_bytes(), false).map_err(|e| format!("The certificate couldn't be saved: {e}"))?;
    Ok(made)
}

/// The kept certificate's fingerprint, if there is one.
pub fn kept_fingerprint(data: &Path) -> Option<String> {
    CertificateDer::from_pem_file(data.join(CERT_FILE)).ok().map(|c| fingerprint(c.as_ref()))
}

fn load(cert_path: &PathBuf, key_path: &PathBuf) -> Result<SelfSigned, String> {
    let cert = CertificateDer::from_pem_file(cert_path).map_err(|e| format!("The certificate {} can't be read: {e}", cert_path.display()))?;
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(|e| format!("The certificate's key {} can't be read: {e}", key_path.display()))?;
    Ok(SelfSigned { cert: cert.as_ref().to_vec(), key: key.secret_der().to_vec() })
}

/// A new self-signed certificate. The names matter little, since Limoniter checks its fingerprint, but they make it
/// read sensibly to anyone who looks.
pub fn make(names: &[String]) -> Result<SelfSigned, String> {
    let mut all: Vec<String> = names.iter().map(|n| n.trim().trim_matches(['[', ']']).to_string()).filter(|n| !n.is_empty()).collect();
    all.push("localhost".into());
    all.dedup();
    let made = rcgen::generate_simple_self_signed(all).or_else(|_| rcgen::generate_simple_self_signed(vec!["localhost".to_string()])).map_err(|e| format!("A certificate couldn't be made: {e}"))?;
    Ok(SelfSigned { cert: made.cert.der().to_vec(), key: made.signing_key.serialize_der() })
}

fn pem(label: &str, der: &[u8]) -> String {
    let base64 = standard_base64(der);
    let lines: Vec<&str> = base64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", lines.join("\n"))
}

fn standard_base64(bytes: &[u8]) -> String {
    let mut text = util::base64url(bytes).replace('-', "+").replace('_', "/");
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    text
}

/// Accepts a server's certificate only if its fingerprint is the one in the pass: the certificate itself is the
/// proof, so its names and dates don't matter (a self-signed one has nobody else to vouch for them). The handshake's
/// signatures are still checked, so only the holder of the certificate's key can answer.
#[derive(Debug)]
pub struct PinnedVerifier {
    fingerprint: String,
    provider: Arc<CryptoProvider>,
}

impl PinnedVerifier {
    pub fn new(fingerprint: &str, provider: Arc<CryptoProvider>) -> PinnedVerifier {
        PinnedVerifier { fingerprint: fingerprint.replace(':', "").to_ascii_lowercase(), provider }
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _intermediates: &[CertificateDer<'_>], _server_name: &ServerName<'_>, _ocsp: &[u8], _now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if fingerprint(end_entity.as_ref()) == self.fingerprint {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// TLS client settings that trust only the certificate with this fingerprint (for the mailbox's HTTPS).
pub fn pinned_client_config(fingerprint: &str) -> rustls::ClientConfig {
    let provider = provider();
    rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("ring's provider has TLS 1.2 and 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedVerifier::new(fingerprint, provider)))
        .with_no_client_auth()
}

/// The same, as iroh's endpoint is given it (`Endpoint::builder().ca_tls_config(...)`), so its relay connection and
/// address discovery trust the pinned certificate.
pub fn pinned_iroh_tls(fingerprint: &str) -> iroh_relay::tls::CaTlsConfig {
    let fingerprint = fingerprint.to_string();
    iroh_relay::tls::CaTlsConfig::custom_server_cert_verifier(Arc::new(move |provider| Ok(Arc::new(PinnedVerifier::new(&fingerprint, provider)) as Arc<dyn ServerCertVerifier>)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_certificate_is_made_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-certs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let made = load_or_make(&dir, &["203.0.113.7".into()]).unwrap();
        let again = load_or_make(&dir, &["something else".into()]).unwrap();
        assert_eq!(made.cert, again.cert, "kept, not made again");
        assert_eq!(made.key, again.key);
        assert_eq!(kept_fingerprint(&dir), Some(made.fingerprint()));
        assert_eq!(made.fingerprint().len(), 64);
        assert!(made.server_config().is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(KEY_FILE)).unwrap().permissions().mode() & 0o777, 0o600, "the key is the relay's alone");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_fingerprint_reads_in_pairs() {
        assert_eq!(fingerprint_for_people("4f1a9c"), "4F:1A:9C");
        assert_eq!(standard_base64(b"\xfb\xff"), "+/8=");
    }
}
