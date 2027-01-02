//! ZIP archives, which many mods (and some DLC) use instead of HashFS.
//!
//! Entry names are normalised (`\` becomes `/`, leading slashes dropped) and
//! any name with a `..` or empty component, or a drive prefix, is **never
//! exposed**: it cannot be listed, found or read. That keeps a hostile archive
//! from naming a path outside the place a caller extracts to, even if the
//! caller forgets to check.
//!
//! Encrypted entries are refused: there is no password handling here. Some mods
//! only carry the *mark* of encryption, over plain data and with false
//! checksums, and the game reads them. Such an entry is read when its bytes
//! prove to be plain (see [`plain_contents`]).

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use flate2::bufread::DeflateDecoder;
use zip::result::ZipError;
use zip::{CompressionMethod, ZipArchive};

use crate::error::ArchiveError;
use crate::hashfs::{DirListing, Limits, join};
use crate::shared::SharedFile;
use crate::{Archive, Format};

/// The names of the subdirectories and of the files in a directory.
type Names = (BTreeSet<String>, BTreeSet<String>);

/// An opened ZIP archive.
#[derive(Clone, Debug)]
pub struct ZipFs<R> {
    archive: ZipArchive<R>,
    limits: Limits,
    /// normalised file path -> index in the archive
    files: Arc<HashMap<String, usize>>,
    /// directory path -> (subdirectory names, file names)
    dirs: Arc<HashMap<String, Names>>,
    /// entries left out because their names were unsafe
    skipped: usize,
}

impl ZipFs<SharedFile> {
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        Self::open_with(path, Limits::default())
    }

    pub fn open_with(path: &Path, limits: Limits) -> Result<Self, ArchiveError> {
        Self::new(SharedFile::new(File::open(path)?), limits)
    }
}

/// `Some(clean path)` for a name that is safe to expose.
fn normalise(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    let name = name.trim_start_matches('/');
    let name = name.trim_end_matches('/');
    if name.is_empty() {
        return None;
    }
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(':') {
            return None;
        }
    }
    Some(name.to_owned())
}

fn map_zip_error(error: ZipError) -> ArchiveError {
    match error {
        ZipError::Io(e) => ArchiveError::Io(e),
        ZipError::InvalidArchive(why) => ArchiveError::Corrupt(why.to_string()),
        ZipError::UnsupportedArchive(why) => ArchiveError::Unsupported(why.to_string()),
        ZipError::FileNotFound => ArchiveError::Corrupt("entry vanished".into()),
        other => ArchiveError::Unsupported(other.to_string()),
    }
}

/// The contents of an entry marked as encrypted, if `raw`, its bytes as they lie in the archive, are plain after all:
/// stored bytes of exactly the declared size, or a deflate stream that gives exactly that size and ends where the
/// entry ends. Encrypted bytes do neither, as ZIP encryption adds a header and leaves no valid stream. The checksum is
/// not compared, because archives marked like this carry false ones.
fn plain_contents(method: CompressionMethod, raw: Vec<u8>, size: u64) -> Option<Vec<u8>> {
    match method {
        CompressionMethod::Stored => (raw.len() as u64 == size).then_some(raw),
        CompressionMethod::Deflated => {
            let mut decoder = DeflateDecoder::new(raw.as_slice());
            let mut out = Vec::new();
            // The size in the directory is a claim: stop one byte past it.
            (&mut decoder).take(size + 1).read_to_end(&mut out).ok()?;
            (out.len() as u64 == size && decoder.total_in() == raw.len() as u64).then_some(out)
        }
        _ => None,
    }
}

impl<R: Read + Seek> ZipFs<R> {
    pub fn new(reader: R, limits: Limits) -> Result<Self, ArchiveError> {
        let mut archive = ZipArchive::new(reader).map_err(map_zip_error)?;
        let count = archive.len();
        if count as u64 > u64::from(limits.max_entries) {
            return Err(ArchiveError::TooLarge {
                what: "entry count",
                value: count as u64,
                limit: limits.max_entries.into(),
            });
        }
        let mut files = HashMap::new();
        let mut dirs: HashMap<String, Names> = HashMap::new();
        dirs.entry(String::new()).or_default();
        let mut skipped = 0;
        for index in 0..count {
            let (name, is_dir) = match archive.by_index_raw(index) {
                Ok(entry) => (entry.name().ok().map(|n| n.into_owned()), entry.is_dir()),
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let Some(path) = name.as_deref().and_then(normalise) else {
                skipped += 1;
                continue;
            };
            let mut parent = String::new();
            let parts: Vec<&str> = path.split('/').collect();
            for (i, part) in parts.iter().enumerate() {
                let last = i + 1 == parts.len();
                let node = dirs.entry(parent.clone()).or_default();
                if last && !is_dir {
                    node.1.insert((*part).to_owned());
                } else {
                    node.0.insert((*part).to_owned());
                }
                parent = join(&parent, part);
                if !last || is_dir {
                    dirs.entry(parent.clone()).or_default();
                }
            }
            if !is_dir {
                files.insert(path, index);
            }
        }
        Ok(Self {
            archive,
            limits,
            files: Arc::new(files),
            dirs: Arc::new(dirs),
            skipped,
        })
    }

    /// Entries whose names were unsafe or unreadable, and so are invisible.
    pub fn skipped_entries(&self) -> usize {
        self.skipped
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    fn check_size(limits: &Limits, value: u64) -> Result<(), ArchiveError> {
        let limit = u64::from(limits.max_entry_bytes);
        if value > limit {
            return Err(ArchiveError::TooLarge {
                what: "entry size",
                value,
                limit,
            });
        }
        Ok(())
    }

    /// Reads the entry at `index` if it is marked as encrypted, and gives `None` if it is not.
    fn read_marked_encrypted(
        &mut self,
        index: usize,
        path: &str,
    ) -> Result<Option<Vec<u8>>, ArchiveError> {
        let mut entry = self.archive.by_index_raw(index).map_err(map_zip_error)?;
        if !entry.encrypted() {
            return Ok(None);
        }
        Self::check_size(&self.limits, entry.size())?;
        Self::check_size(&self.limits, entry.compressed_size())?;
        let mut raw = Vec::new();
        entry.read_to_end(&mut raw)?;
        plain_contents(entry.compression(), raw, entry.size())
            .map(Some)
            .ok_or_else(|| ArchiveError::Encrypted(path.to_owned()))
    }
}

impl<R: Read + Seek + Clone + Send + Sync + 'static> Archive for ZipFs<R> {
    fn fork(&self) -> Box<dyn Archive> {
        Box::new(self.clone())
    }

    fn format(&self) -> Format {
        Format::Zip
    }

    fn exists(&self, path: &str) -> bool {
        let path = path.trim_matches('/');
        self.files.contains_key(path) || self.dirs.contains_key(path)
    }

    fn is_directory(&self, path: &str) -> bool {
        self.dirs.contains_key(path.trim_matches('/'))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        let key = path.trim_matches('/');
        let Some(&index) = self.files.get(key) else {
            return Err(if self.dirs.contains_key(key) {
                ArchiveError::WrongKind(path.to_owned())
            } else {
                ArchiveError::NotFound(path.to_owned())
            });
        };
        if let Some(contents) = self.read_marked_encrypted(index, path)? {
            return Ok(contents);
        }
        let mut entry = self.archive.by_index(index).map_err(map_zip_error)?;
        let size = entry.size();
        Self::check_size(&self.limits, size)?;
        // The size in the directory is a claim: stop one byte past it.
        let mut out = Vec::with_capacity(size as usize);
        (&mut entry)
            .take(size + 1)
            .read_to_end(&mut out)
            .map_err(|e| ArchiveError::Corrupt(format!("\"{path}\" does not inflate: {e}")))?;
        if out.len() as u64 != size {
            return Err(ArchiveError::Corrupt(format!(
                "\"{path}\" inflates to a different size than its header says"
            )));
        }
        Ok(out)
    }

    fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        let key = path.trim_matches('/');
        match self.dirs.get(key) {
            Some((dirs, files)) => Ok(DirListing {
                dirs: dirs.iter().cloned().collect(),
                files: files.iter().cloned().collect(),
            }),
            None if self.files.contains_key(key) => Err(ArchiveError::WrongKind(path.to_owned())),
            None => Err(ArchiveError::NotFound(path.to_owned())),
        }
    }

    fn hidden_names(&self) -> usize {
        self.skipped
    }

    fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError> {
        let dir = dir.trim_matches('/');
        if !self.dirs.contains_key(dir) {
            return Err(ArchiveError::NotFound(dir.to_owned()));
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut found: Vec<String> = self
            .files
            .keys()
            .filter(|p| p.starts_with(&prefix))
            .cloned()
            .collect();
        if found.len() > self.limits.max_walk_files {
            return Err(ArchiveError::TooLarge {
                what: "listed files",
                value: found.len() as u64,
                limit: self.limits.max_walk_files as u64,
            });
        }
        found.sort_unstable();
        Ok(found)
    }
}
