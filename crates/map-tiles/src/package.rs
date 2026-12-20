//! What the vector package code shares: the error type, file naming and
//! digesting, and the build fingerprint behind a map ID.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// What can go wrong writing or reading a package.
#[derive(Debug)]
pub enum PackageError {
    Io(io::Error),
    /// The file is not a package of the format.
    Format(String),
    Json(serde_json::Error),
    /// The file is not what its manifest says.
    Mismatch(String),
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Format(what) => write!(f, "package format error: {what}"),
            Self::Json(e) => write!(f, "manifest error: {e}"),
            Self::Mismatch(what) => write!(f, "package does not match its manifest: {what}"),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<io::Error> for PackageError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<serde_json::Error> for PackageError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// The manifest's path for a package: `<package>.manifest.json`.
#[must_use]
pub fn manifest_path(package: &Path) -> PathBuf {
    with_suffix(package, ".manifest.json")
}

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub(crate) fn digest_file(path: &Path) -> io::Result<(String, u64)> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 20];
    let mut size = 0_u64;
    loop {
        let read = io::Read::read(&mut file, &mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    let digest = hasher.finalize();
    Ok((digest.iter().map(|b| format!("{b:02x}")).collect(), size))
}

/// A fingerprint over a build's inputs: BLAKE3 of the length-prefixed parts,
/// written `blake3:<hex>`. The parts are the caller's to choose (PLAN 7.4:
/// game and parser version, ordered archive identities, settings, projection,
/// style revision); the same parts in the same order always give the same id.
#[derive(Default)]
pub struct Fingerprint(blake3::Hasher);

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fingerprint(..)")
    }
}

impl Fingerprint {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one part. Each part is preceded by its length so that `"ab","c"`
    /// and `"a","bc"` differ.
    pub fn part(&mut self, bytes: impl AsRef<[u8]>) -> &mut Self {
        let bytes = bytes.as_ref();
        self.0.update(&(bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
        self
    }

    #[must_use]
    pub fn finish(&self) -> String {
        format!("blake3:{}", self.0.finalize().to_hex())
    }
}
