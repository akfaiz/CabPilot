//! Read-only access to SCS game archives and unpacked mod folders, for map extraction.
//!
//! Archives are **untrusted input**: a mod can be anything. Every size, count
//! and offset read from a file is checked against the file's real length and
//! against [`Limits`] before it is used to allocate or seek, decompression
//! output is bounded, and nothing here writes to disk. Callers that write
//! files must not use entry names as paths without their own checks.
//!
//! Supported: HashFS version 1 and 2 (`SCS#` magic, CityHash64 path hashes)
//! with plain and zlib entries (and small GDeflate textures, through `read_texture`), and ZIP archives (stored and deflate; mods
//! often use them). Not supported, and reported as errors rather than skipped
//! silently: other hash methods, GDeflate entries that are not textures, encrypted ZIP entries and
//! other ZIP compression methods. [`open`] picks the reader from the file's
//! first bytes, never from its extension.

mod cityhash;
mod error;
mod folder;
mod hashfs;
mod shared;
mod texture;
mod zipfs;

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub use cityhash::city_hash64;
pub use error::ArchiveError;
pub use folder::{FolderFile, FolderFs, scan_folder};
pub use hashfs::{Compression, DirListing, Entry, HashFs, Limits, Version};
pub use shared::SharedFile;
pub use texture::{Texture, TextureHeader};
pub use zipfs::ZipFs;

/// What both container formats offer. Paths use `/`, have no leading or
/// trailing slash, and the root directory is `""`.
pub trait Archive: Send + Sync {
    /// Another reader of the same archive, for another thread. It costs little.
    fn fork(&self) -> Box<dyn Archive>;
    /// Which container this is.
    fn format(&self) -> Format;
    /// Is there a file or directory at `path`?
    fn exists(&self, path: &str) -> bool;
    /// Is there a directory at `path`?
    fn is_directory(&self, path: &str) -> bool;
    /// The bytes of the file at `path`, inflated and bounded by the limits.
    fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError>;
    /// The names inside the directory at `path`.
    fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError>;
    /// As [`Archive::read_texture`] for a texture of up to `limit` bytes of pixels.
    fn read_large_texture(&mut self, path: &str, _limit: usize) -> Result<Texture, ArchiveError> {
        Err(ArchiveError::NotFound(path.to_owned()))
    }
    /// What a HashFS version 2 archive says of the texture at `path`.
    fn texture_header(&self, path: &str) -> Result<TextureHeader, ArchiveError> {
        Err(ArchiveError::NotFound(path.to_owned()))
    }
    /// The image of the texture at `path` (a `.tobj` path of a HashFS version 2
    /// archive), as RGBA. Other containers have none.
    fn read_texture(&mut self, path: &str) -> Result<Texture, ArchiveError> {
        Err(ArchiveError::NotFound(path.to_owned()))
    }
    /// Every listed file under `dir`, sorted.
    fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError>;
    /// Names in the archive that are left out of listings because they cannot
    /// be exposed safely: not valid UTF-8 (HashFS) or an unsafe path (ZIP).
    /// Counts what has been listed so far.
    fn hidden_names(&self) -> usize;
}

/// Top-level folders the game and its mods use. Some archives (the game's own
/// `locale.scs`, most v1 mod archives) store no listing for the root, so their
/// contents can only be reached by name; probing these finds everything under
/// the usual folders. Files stored directly in the root of such an archive
/// cannot be discovered this way (look them up by name).
pub const KNOWN_ROOTS: &[&str] = &[
    "automat",
    "contentbrowser",
    "custom",
    "def",
    "effect",
    "font",
    "locale",
    "map",
    "material",
    "model",
    "model2",
    "prefab",
    "prefab2",
    "road_template",
    "sound",
    "system",
    "ui",
    "uilab",
    "umatlib",
    "unit",
    "vehicle",
];

/// What [`walk_all`] found and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    /// Every file found, sorted.
    pub files: Vec<String>,
    /// Names left out because they are not valid UTF-8 or not safe paths.
    pub hidden_names: usize,
    /// `true` when the root listing existed; `false` when the walk started
    /// from [`KNOWN_ROOTS`], so files directly in the root are not included.
    pub root_listed: bool,
}

/// Every file in the archive that can be reached: from the root listing when
/// there is one, otherwise from the folders in [`KNOWN_ROOTS`] that exist.
pub fn walk_all(archive: &mut dyn Archive) -> Result<Walk, ArchiveError> {
    if archive.is_directory("") {
        let files = archive.walk_files("")?;
        return Ok(Walk {
            files,
            hidden_names: archive.hidden_names(),
            root_listed: true,
        });
    }
    let mut files = Vec::new();
    for root in KNOWN_ROOTS {
        if archive.is_directory(root) {
            files.extend(archive.walk_files(root)?);
        }
    }
    files.sort_unstable();
    files.dedup();
    Ok(Walk {
        files,
        hidden_names: archive.hidden_names(),
        root_listed: false,
    })
}

/// The container format of an opened archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    HashFs(Version),
    Zip,
    /// Loose files in a folder.
    Folder,
}

/// The container of the archive file at `path`, by its first bytes alone. A
/// header that [`open`] would refuse is an error; an archive that passes can
/// still fail to open.
pub fn probe(path: &Path) -> Result<Format, ArchiveError> {
    let mut head = Vec::new();
    File::open(path)?.take(12).read_to_end(&mut head)?;
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(Format::Zip);
    }
    hashfs::version_in(&head).map(Format::HashFs)
}

/// Opens the archive at `path`, choosing HashFS or ZIP by its first bytes; a
/// folder is served as it is.
pub fn open(path: &Path, limits: Limits) -> Result<Box<dyn Archive>, ArchiveError> {
    if path.is_dir() {
        return Ok(Box::new(FolderFs::open_with(path, limits)?));
    }
    let mut magic = [0_u8; 4];
    let mut file = File::open(path)?;
    let got = file.read(&mut magic)?;
    drop(file);
    if got == 4 && &magic == b"SCS#" {
        Ok(Box::new(HashFs::open_with(path, limits)?))
    } else if got == 4 && (&magic == b"PK\x03\x04" || &magic == b"PK\x05\x06") {
        Ok(Box::new(ZipFs::open_with(path, limits)?))
    } else {
        Err(ArchiveError::NotHashFs)
    }
}
