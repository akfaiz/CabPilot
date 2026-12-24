//! The server's long-lived identity: a random id, an ECDSA P-256 key and a
//! self-signed certificate. Clients do not trust certificate authorities or
//! host names; they pin the SHA-256 of the server's public key (the
//! SubjectPublicKeyInfo), which the QR code carries.
//!
//! Three files live in the identity directory:
//!
//! * `server.key`: the PKCS#8 private key, sealed by a [`KeyProtector`].
//! * `server.crt`: the DER certificate.
//! * `server.id`: the server id. Written last, so its presence marks a
//!   complete identity.
//!
//! An identity is never silently replaced. Half-written setup (no `server.id`)
//! is redone; anything wrong with a complete identity is an error, because a
//! changed key means every paired device must re-pair.

use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::protect::KeyProtector;
use crate::util::{base64url, hex, random, sha256};

const KEY_FILE: &str = "server.key";
const CERT_FILE: &str = "server.crt";
const ID_FILE: &str = "server.id";

#[derive(Debug)]
pub enum IdentityError {
    Io(io::Error),
    /// A complete identity exists but cannot be used. Needs the administrator.
    Corrupt(&'static str),
    Crypto(String),
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "identity storage error: {error}"),
            Self::Corrupt(what) => write!(
                f,
                "the saved server identity is unusable ({what}); reset it explicitly and re-pair devices"
            ),
            Self::Crypto(message) => write!(f, "identity cryptography error: {message}"),
        }
    }
}

impl std::error::Error for IdentityError {}

impl From<io::Error> for IdentityError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct Identity {
    server_id: String,
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
    fingerprint: [u8; 32],
}

// Never print key material.
impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("server_id", &self.server_id)
            .field("fingerprint", &self.fingerprint_text())
            .finish_non_exhaustive()
    }
}

/// The TLS crypto backend: `ring`.
///
/// rustls marks this constructor deprecated because the `ring` backend has no
/// post-quantum key exchange; its suggested replacement, `aws-lc-rs`, needs
/// NASM and CMake on Windows MSVC. This link is a short-lived session on a
/// private network, protected by key pinning, so classic key exchange (X25519,
/// P-256) is accepted for now. Revisit when the build tools are a given.
#[allow(deprecated)]
pub fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn crypto(error: impl fmt::Display) -> IdentityError {
    IdentityError::Crypto(error.to_string())
}

/// Write `bytes` so that readers see either the old file or the new one. On
/// Unix only this user can read the file, from the moment it exists.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    // The mode counts only for a new file, so one left behind must not be used.
    match fs::remove_file(&temporary) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temporary)?.write_all(bytes)?;
    fs::rename(&temporary, path)
}

/// The identity's folder, which on Unix only this user can enter.
fn create_private_dir(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        // Applies to missing parents too; they are CabPilot's own data folder.
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    }
    builder.create(directory)
}

impl Identity {
    /// Load the identity from `directory`, creating it on first use.
    pub fn load_or_create(
        directory: &Path,
        protector: &dyn KeyProtector,
    ) -> Result<Self, IdentityError> {
        create_private_dir(directory)?;
        let paths = Paths::new(directory);
        if paths.id.exists() {
            Self::load(&paths, protector)
        } else {
            Self::create(&paths, protector)
        }
    }

    fn create(paths: &Paths, protector: &dyn KeyProtector) -> Result<Self, IdentityError> {
        let server_id = hex(&random::<16>());

        // P-256: the most widely supported ECDSA curve (rcgen's default is P-384).
        let key_pair = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(crypto)?;
        let mut params =
            CertificateParams::new(vec!["cabpilot.local".to_owned()]).map_err(crypto)?;
        let mut name = DistinguishedName::new();
        name.push(
            DnType::CommonName,
            format!("CabPilot server {}", &server_id[..8]),
        );
        name.push(DnType::OrganizationName, "CabPilot");
        params.distinguished_name = name;
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        // Pinning replaces the validity check, so the certificate is made to
        // outlive any plausible installation instead of expiring on a date
        // that would silently break every paired device.
        params.not_before = rcgen::date_time_ymd(2020, 1, 1);
        params.not_after = rcgen::date_time_ymd(2100, 1, 1);
        let certificate = params.self_signed(&key_pair).map_err(crypto)?;

        let key_der = key_pair.serialize_der();
        let cert_der = certificate.der().to_vec();

        write_atomic(&paths.key, &protector.protect(&key_der)?)?;
        write_atomic(&paths.cert, &cert_der)?;
        write_atomic(&paths.id, server_id.as_bytes())?;

        Self::assemble(server_id, cert_der, key_der)
    }

    fn load(paths: &Paths, protector: &dyn KeyProtector) -> Result<Self, IdentityError> {
        let server_id = fs::read_to_string(&paths.id)?.trim().to_owned();
        if server_id.len() != 32
            || !server_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(IdentityError::Corrupt("server id"));
        }
        let cert_der =
            fs::read(&paths.cert).map_err(|_| IdentityError::Corrupt("certificate missing"))?;
        let sealed = fs::read(&paths.key).map_err(|_| IdentityError::Corrupt("key missing"))?;
        let key_der = protector
            .unprotect(&sealed)
            .map_err(|_| IdentityError::Corrupt("key cannot be unsealed by this user"))?;
        Self::assemble(server_id, cert_der, key_der)
    }

    fn assemble(
        server_id: String,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, IdentityError> {
        let key_pair =
            KeyPair::try_from(key_der.as_slice()).map_err(|_| IdentityError::Corrupt("key"))?;
        let fingerprint = sha256(&rcgen::PublicKeyData::subject_public_key_info(&key_pair));
        let identity = Self {
            server_id,
            cert_der,
            key_der,
            fingerprint,
        };
        // Proves that the key and the certificate belong together.
        identity
            .tls_config()
            .map_err(|_| IdentityError::Corrupt("key does not match certificate"))?;
        Ok(identity)
    }

    /// Stable random id of this installation (32 lowercase hex characters).
    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    /// SHA-256 of the public key, base64url without padding (43 characters).
    pub fn fingerprint_text(&self) -> String {
        base64url(&self.fingerprint)
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    /// The DER certificate, for tests and diagnostics.
    pub fn certificate_der(&self) -> &[u8] {
        &self.cert_der
    }

    /// TLS 1.2 and 1.3 (Android 8 and 9 have no TLS 1.3), HTTP/1.1 only, no client certificates.
    pub fn tls_config(&self) -> Result<Arc<rustls::ServerConfig>, rustls::Error> {
        let mut config = rustls::ServerConfig::builder_with_provider(crypto_provider())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(self.cert_der.clone())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone())),
            )?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }
}

struct Paths {
    key: PathBuf,
    cert: PathBuf,
    id: PathBuf,
}

impl Paths {
    fn new(directory: &Path) -> Self {
        Self {
            key: directory.join(KEY_FILE),
            cert: directory.join(CERT_FILE),
            id: directory.join(ID_FILE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::Unprotected;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cabpilot-test-{name}-{}", hex(&random::<6>())));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_once_then_loads_the_same_identity() {
        let dir = temp_dir("identity");
        let first = Identity::load_or_create(&dir, &Unprotected).unwrap();
        let second = Identity::load_or_create(&dir, &Unprotected).unwrap();
        assert_eq!(first.server_id(), second.server_id());
        assert_eq!(first.fingerprint(), second.fingerprint());
        assert_eq!(first.certificate_der(), second.certificate_der());
        assert_eq!(first.server_id().len(), 32);
        assert_eq!(
            first.fingerprint_text().len(),
            cabpilot_protocol::pairing_uri::FINGERPRINT_LEN
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fingerprint_is_the_sha256_of_the_certificates_public_key_info() {
        let dir = temp_dir("fingerprint");
        let identity = Identity::load_or_create(&dir, &Unprotected).unwrap();
        let (_, certificate) =
            x509_parser::parse_x509_certificate(identity.certificate_der()).unwrap();
        // This is exactly what Android's `X509Certificate.getPublicKey().getEncoded()` returns.
        let spki = certificate.tbs_certificate.subject_pki.raw;
        assert_eq!(sha256(spki), identity.fingerprint());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_key_is_ecdsa_p256_as_documented() {
        let dir = temp_dir("curve");
        let identity = Identity::load_or_create(&dir, &Unprotected).unwrap();
        let der = identity.certificate_der();
        let contains = |needle: &[u8]| der.windows(needle.len()).any(|w| w == needle);
        assert!(
            contains(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]),
            "prime256v1 curve OID"
        );
        assert!(
            contains(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02]),
            "ecdsa-with-SHA256"
        );
        assert!(!contains(&[0x2b, 0x81, 0x04, 0x00, 0x22]), "not P-384");
        fs::remove_dir_all(dir).unwrap();
    }

    /// The certificate and pin the Kotlin client tests against. The key was
    /// thrown away; only the public certificate is kept.
    const SHARED_FIXTURE: &str =
        include_str!("../../../docs/protocol/fixtures/server-certificate.json");

    #[test]
    fn shared_certificate_fixture_has_the_pin_both_languages_derive() {
        let fixture: serde_json::Value = serde_json::from_str(SHARED_FIXTURE).unwrap();
        let der = crate::util::base64_decode(fixture["certificateDerBase64"].as_str().unwrap());
        let (_, certificate) = x509_parser::parse_x509_certificate(&der).unwrap();
        let pin = base64url(&sha256(certificate.tbs_certificate.subject_pki.raw));
        assert_eq!(pin, fixture["pin"].as_str().unwrap());
        assert_eq!(pin.len(), cabpilot_protocol::pairing_uri::FINGERPRINT_LEN);
    }

    /// Regenerates the fixture: `cargo test -p companion-server print_certificate_fixture -- --ignored --nocapture`
    #[test]
    #[ignore = "prints a new fixture; run by hand"]
    fn print_certificate_fixture() {
        use base64::Engine as _;
        let dir = temp_dir("fixture");
        let identity = Identity::load_or_create(&dir, &Unprotected).unwrap();
        let json = serde_json::json!({
            "_comment": "A throwaway server certificate (the key was discarded) and its pin: SHA-256 of the SubjectPublicKeyInfo, base64url. Rust (companion-server) and Kotlin (apps/android core) must derive the same pin from the same certificate.",
            "certificateDerBase64": base64::engine::general_purpose::STANDARD.encode(identity.certificate_der()),
            "pin": identity.fingerprint_text(),
        });
        println!("{}", serde_json::to_string_pretty(&json).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_installations_never_share_an_identity() {
        let (a, b) = (temp_dir("a"), temp_dir("b"));
        let first = Identity::load_or_create(&a, &Unprotected).unwrap();
        let second = Identity::load_or_create(&b, &Unprotected).unwrap();
        assert_ne!(first.server_id(), second.server_id());
        assert_ne!(first.fingerprint(), second.fingerprint());
        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn a_damaged_complete_identity_is_an_error_not_a_new_identity() {
        let dir = temp_dir("damaged");
        let original = Identity::load_or_create(&dir, &Unprotected).unwrap();
        fs::write(dir.join(KEY_FILE), b"garbage").unwrap();
        assert!(matches!(
            Identity::load_or_create(&dir, &Unprotected),
            Err(IdentityError::Corrupt(_))
        ));
        // And the id file was not rewritten.
        assert_eq!(
            fs::read_to_string(dir.join(ID_FILE)).unwrap(),
            original.server_id()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_certificate_for_another_key_is_rejected() {
        let (a, b) = (temp_dir("mismatch-a"), temp_dir("mismatch-b"));
        Identity::load_or_create(&a, &Unprotected).unwrap();
        Identity::load_or_create(&b, &Unprotected).unwrap();
        fs::copy(b.join(CERT_FILE), a.join(CERT_FILE)).unwrap();
        assert!(matches!(
            Identity::load_or_create(&a, &Unprotected),
            Err(IdentityError::Corrupt(_))
        ));
        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn interrupted_first_setup_is_redone() {
        let dir = temp_dir("interrupted");
        fs::write(dir.join(KEY_FILE), b"half written").unwrap();
        let identity = Identity::load_or_create(&dir, &Unprotected).unwrap();
        assert!(Identity::load_or_create(&dir, &Unprotected).is_ok());
        assert_eq!(identity.server_id().len(), 32);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn debug_output_has_no_key_material() {
        let dir = temp_dir("debug");
        let identity = Identity::load_or_create(&dir, &Unprotected).unwrap();
        let text = format!("{identity:?}");
        assert!(text.contains("fingerprint"));
        assert!(!text.contains("key_der"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_identity() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = temp_dir("mode");
        let dir = root.join("identity");
        Identity::load_or_create(&dir, &Unprotected).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(KEY_FILE)), 0o600);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn with_dpapi_the_key_file_is_not_a_readable_pkcs8_key() {
        let dir = temp_dir("dpapi");
        let identity = Identity::load_or_create(&dir, &crate::protect::Dpapi).unwrap();
        let on_disk = fs::read(dir.join(KEY_FILE)).unwrap();
        assert!(KeyPair::try_from(on_disk.as_slice()).is_err());
        let again = Identity::load_or_create(&dir, &crate::protect::Dpapi).unwrap();
        assert_eq!(identity.fingerprint(), again.fingerprint());
        // The same files cannot be loaded without the protector.
        assert!(Identity::load_or_create(&dir, &Unprotected).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
