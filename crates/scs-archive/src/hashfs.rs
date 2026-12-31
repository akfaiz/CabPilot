//! The HashFS container (versions 1 and 2).
//!
//! Layout, as observed in the game's own archives and described by the MIT
//! licensed TsMap and ScsFileBrowser projects (read for the format only; this
//! code is written fresh):
//!
//! ```text
//! 0x00 u32  magic "SCS#"           0x08 u32 hash method "CITY"
//! 0x04 u16  version                0x0c u32 entry count
//! 0x06 u16  salt
//! v1: 0x10 u32 offset of the entry table; entries are 0x20 bytes:
//!     hash u64, offset u64, flags u32 (1 = directory, 2 = zlib), crc u32,
//!     size u32, stored size u32
//! v2: 0x10 u32 entry table size (zlib)   0x14 u32 metadata word count
//!     0x18 u32 metadata table size (zlib)
//!     0x1c u64 entry table offset        0x24 u64 metadata table offset
//!     entries are 16 bytes: hash u64, first metadata word u32, word count
//!     u16, flags u16 (bit 0 = directory). A metadata word is a type in its
//!     top byte (0x80 plain, 0x81 directory) and the word offset of a 16 byte
//!     descriptor in the low three bytes. Descriptor words: stored size
//!     (28 bits) and compression (top 4 bits), size (28 bits), unused, and
//!     the data offset divided by 16.
//! ```
//!
//! A path is hashed as `<salt in decimal, if nonzero><path>` with no leading
//! or trailing slash. The root directory is the empty path.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use flate2::read::ZlibDecoder;

use crate::cityhash::city_hash64;
use crate::error::ArchiveError;
use crate::shared::SharedFile;
use crate::texture::{ImageInfo, Texture, gdeflate_inflate, gdeflate_inflate_tiles};

const MAGIC: u32 = u32::from_le_bytes(*b"SCS#");
const HASH_METHOD_CITY: u32 = u32::from_le_bytes(*b"CITY");
const V2_HEADER_LEN: usize = 0x2c;
const V1_ENTRY_LEN: usize = 0x20;
const V2_ENTRY_LEN: usize = 0x10;

/// Metadata word types of a texture entry (see `texture.rs`).
const META_IMAGE: u32 = 0x01;
const META_TEXTURE_DATA: u32 = 0x82;
const META_PLAIN: u32 = 0x80;
const META_DIRECTORY: u32 = 0x81;

/// Upper bounds applied to everything read from an archive.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most entries an archive may declare.
    pub max_entries: u32,
    /// Largest entry or metadata table, stored or inflated, in bytes.
    pub max_table_bytes: u32,
    /// Largest single entry, inflated, in bytes.
    pub max_entry_bytes: u32,
    /// Most files [`HashFs::walk_files`] returns.
    pub max_walk_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 4_000_000,
            max_table_bytes: 256 * 1024 * 1024,
            max_entry_bytes: 512 * 1024 * 1024,
            max_walk_files: 4_000_000,
        }
    }
}

/// The container version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V1,
    V2,
}

/// How an entry's bytes are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Zlib,
    /// DirectStorage GDeflate (3), used for textures. Only [`HashFs::read_texture`]
    /// reads it.
    GDeflate,
    /// A method this reader does not implement.
    Other(u8),
}

/// One file or directory in the archive.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    hash: u64,
    directory: bool,
    /// `None` for entries without plain data (textures with mip levels).
    data: Option<Data>,
    /// What a texture entry says about its image and where its pixels are.
    texture: Option<(ImageInfo, Data)>,
}

#[derive(Clone, Copy, Debug)]
struct Data {
    offset: u64,
    stored: u32,
    size: u32,
    compression: Compression,
}

impl Entry {
    /// The path hash this entry is stored under.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    pub fn is_directory(&self) -> bool {
        self.directory
    }

    /// The inflated size, if the entry has plain data.
    pub fn size(&self) -> Option<u32> {
        self.data.map(|d| d.size)
    }

    pub fn compression(&self) -> Option<Compression> {
        self.data.map(|d| d.compression)
    }
}

/// The names inside one directory. Directory names carry no slash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirListing {
    pub dirs: Vec<String>,
    pub files: Vec<String>,
}

/// An opened archive.
#[derive(Clone, Debug)]
pub struct HashFs<R> {
    reader: R,
    len: u64,
    version: Version,
    salt: u16,
    limits: Limits,
    entries: Arc<HashMap<u64, Entry>>,
    /// directory hash -> names in its listing that are not valid UTF-8
    hidden: HashMap<u64, usize>,
}

impl HashFs<SharedFile> {
    /// Opens the archive at `path` with the default [`Limits`].
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        Self::open_with(path, Limits::default())
    }

    pub fn open_with(path: &Path, limits: Limits) -> Result<Self, ArchiveError> {
        Self::new(SharedFile::new(File::open(path)?), limits)
    }
}

/// The version in the first 12 bytes of a HashFS file, if this reader knows it
/// and the way the paths are hashed.
pub(crate) fn version_in(head: &[u8]) -> Result<Version, ArchiveError> {
    if head.len() < 12 || le32(head, 0) != MAGIC {
        return Err(ArchiveError::NotHashFs);
    }
    let method = le32(head, 8);
    if method != HASH_METHOD_CITY {
        return Err(ArchiveError::UnsupportedHashMethod(method));
    }
    match le16(head, 4) {
        1 => Ok(Version::V1),
        2 => Ok(Version::V2),
        other => Err(ArchiveError::UnsupportedVersion(other)),
    }
}

impl<R: Read + Seek> HashFs<R> {
    /// Reads the header and entry table of `reader`.
    pub fn new(mut reader: R, limits: Limits) -> Result<Self, ArchiveError> {
        let len = reader.seek(SeekFrom::End(0))?;
        let mut head = [0_u8; V2_HEADER_LEN];
        let have = len.min(V2_HEADER_LEN as u64) as usize;
        reader.seek(SeekFrom::Start(0))?;
        reader.read_exact(&mut head[..have])?;
        if have < 0x14 {
            return Err(ArchiveError::NotHashFs);
        }
        let version = version_in(&head)?;
        let salt = le16(&head, 6);
        let count = le32(&head, 0x0c);
        if count > limits.max_entries {
            return Err(ArchiveError::TooLarge {
                what: "entry count",
                value: count.into(),
                limit: limits.max_entries.into(),
            });
        }
        let entries = match version {
            Version::V1 => read_v1_table(&mut reader, len, &head, count, &limits)?,
            Version::V2 => {
                if have < V2_HEADER_LEN {
                    return Err(ArchiveError::Corrupt("header is cut short".into()));
                }
                read_v2_table(&mut reader, len, &head, count, &limits)?
            }
        };
        Ok(Self {
            reader,
            len,
            version,
            salt,
            limits,
            entries: Arc::new(entries),
            hidden: HashMap::new(),
        })
    }

    pub fn version(&self) -> Version {
        self.version
    }

    pub fn salt(&self) -> u16 {
        self.salt
    }

    /// Distinct entries (an archive may repeat a hash; the last one wins).
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// The hash `path` is stored under in this archive.
    pub fn path_hash(&self, path: &str) -> u64 {
        let path = path.trim_matches('/');
        if self.salt == 0 {
            city_hash64(path.as_bytes())
        } else {
            city_hash64(format!("{}{}", self.salt, path).as_bytes())
        }
    }

    /// The entry stored under `path`, if any.
    pub fn find(&self, path: &str) -> Option<&Entry> {
        self.entries.get(&self.path_hash(path))
    }

    /// The bytes of the file at `path`, inflated.
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        let entry = *self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        if entry.directory {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        }
        if entry.data.is_none() {
            return Err(ArchiveError::NoPlainData(path.to_owned()));
        }
        self.read_entry(&entry)
    }

    /// The names inside the directory at `path` (`""` is the root).
    pub fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        let entry = *self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        if !entry.directory {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        }
        let bytes = self.read_entry(&entry)?;
        let (listing, hidden) = match self.version {
            Version::V1 => parse_v1_listing(&bytes),
            Version::V2 => parse_v2_listing(&bytes)?,
        };
        self.hidden.insert(entry.hash, hidden);
        Ok(listing)
    }

    /// Names seen so far in directory listings that were left out because
    /// they are not valid UTF-8. Archives made on non-UTF-8 systems (this was
    /// seen in mods with Polish file names) store names as raw bytes in the
    /// author's code page; the game hashes those bytes, and a Rust string
    /// cannot carry them, so such names are counted, not guessed.
    pub fn hidden_names(&self) -> usize {
        self.hidden.values().sum()
    }

    /// Every file path under `dir`, by walking directory listings. Archives
    /// can omit listings, so a file that is not listed is not found here even
    /// though [`find`](Self::find) can still reach it by name. Stops at
    /// [`Limits::max_walk_files`]; directories already visited are skipped, so
    /// a listing that points back up cannot loop.
    pub fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError> {
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        let mut pending = vec![dir.trim_matches('/').to_owned()];
        while let Some(current) = pending.pop() {
            if !seen.insert(self.path_hash(&current)) {
                continue;
            }
            let listing = match self.list(&current) {
                Ok(listing) => listing,
                // A listed directory whose entry is missing is skipped, not fatal.
                Err(ArchiveError::NotFound(_)) if current != dir.trim_matches('/') => continue,
                Err(e) => return Err(e),
            };
            for name in listing.files {
                if files.len() >= self.limits.max_walk_files {
                    return Err(ArchiveError::TooLarge {
                        what: "listed files",
                        value: files.len() as u64 + 1,
                        limit: self.limits.max_walk_files as u64,
                    });
                }
                files.push(join(&current, &name));
            }
            for name in listing.dirs.into_iter().rev() {
                pending.push(join(&current, &name));
            }
        }
        files.sort_unstable();
        Ok(files)
    }

    fn read_entry(&mut self, entry: &Entry) -> Result<Vec<u8>, ArchiveError> {
        let data = entry
            .data
            .ok_or_else(|| ArchiveError::Corrupt("entry has no plain data".into()))?;
        if data.size > self.limits.max_entry_bytes {
            return Err(ArchiveError::TooLarge {
                what: "entry size",
                value: data.size.into(),
                limit: self.limits.max_entry_bytes.into(),
            });
        }
        let end = data
            .offset
            .checked_add(data.stored.into())
            .ok_or_else(|| ArchiveError::Corrupt("entry offset overflows".into()))?;
        if end > self.len {
            return Err(ArchiveError::Corrupt(format!(
                "entry data at {}..{end} is past the end of the file ({})",
                data.offset, self.len
            )));
        }
        self.reader.seek(SeekFrom::Start(data.offset))?;
        match data.compression {
            Compression::None => {
                if data.stored != data.size {
                    return Err(ArchiveError::Corrupt(
                        "stored and real size differ without compression".into(),
                    ));
                }
                let mut out = vec![0_u8; data.size as usize];
                self.reader.read_exact(&mut out)?;
                Ok(out)
            }
            Compression::Zlib => {
                let source = (&mut self.reader).take(data.stored.into());
                inflate_exact(source, data.size as usize, "entry")
            }
            Compression::GDeflate => Err(ArchiveError::UnsupportedCompression(3)),
            Compression::Other(code) => Err(ArchiveError::UnsupportedCompression(code)),
        }
    }

    /// The stored bytes of the texture data at `path`, as they are in the archive.
    ///
    /// # Errors
    /// If there is no such texture or its data lies outside the archive.
    pub fn texture_stored(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        let entry = *self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        let Some((_, data)) = entry.texture else {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        };
        let end = data
            .offset
            .checked_add(data.stored.into())
            .filter(|end| *end <= self.len)
            .ok_or_else(|| ArchiveError::Corrupt(format!("texture \"{path}\" is past the end")))?;
        debug_assert!(end >= data.offset);
        self.reader.seek(SeekFrom::Start(data.offset))?;
        let mut stored = vec![0_u8; data.stored as usize];
        self.reader.read_exact(&mut stored)?;
        Ok(stored)
    }

    /// The image of a large texture at `path` (a `.tobj` path), as RGBA: as
    /// [`HashFs::read_texture`], for textures of up to `limit` bytes of pixels
    /// and any number of tiles, such as the world picture under the game's map.
    ///
    /// # Errors
    /// If there is no such texture, it is not an 8-bit one-level image, it is
    /// larger than `limit`, or its data is damaged.
    pub fn read_large_texture(
        &mut self,
        path: &str,
        limit: usize,
    ) -> Result<Texture, ArchiveError> {
        let entry = *self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        let Some((info, data)) = entry.texture else {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        };
        if data.compression != Compression::GDeflate {
            return Err(ArchiveError::Unsupported(format!(
                "\"{path}\": texture data with compression {:?}",
                data.compression
            )));
        }
        if data.size as usize > limit || data.stored as usize > limit + limit / 8 + 64 * 1024 {
            return Err(ArchiveError::TooLarge {
                what: "texture size",
                value: data.size.into(),
                limit: limit as u64,
            });
        }
        let stored = self.texture_stored(path)?;
        let pixels = gdeflate_inflate_tiles(&stored, data.size as usize, limit)?;
        info.texture(path, &pixels)
    }

    /// What the archive says of the texture at `path` (a `.tobj` path): its size,
    /// mip levels, DXGI format and the sizes of its data, stored and unpacked.
    ///
    /// # Errors
    /// If there is no such texture.
    pub fn texture_header(&self, path: &str) -> Result<crate::TextureHeader, ArchiveError> {
        let entry = self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        let Some((info, data)) = entry.texture else {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        };
        Ok(crate::TextureHeader {
            width: info.width,
            height: info.height,
            mips: info.mips,
            format: info.format,
            stored: data.stored.into(),
            size: data.size.into(),
        })
    }

    /// The image of the texture at `path` (a `.tobj` path), as RGBA. Reads
    /// single-level 8-bit RGBA or BGRA textures of up to 64 KiB of pixels, which
    /// covers the game's small interface images; anything else is an error.
    pub fn read_texture(&mut self, path: &str) -> Result<Texture, ArchiveError> {
        let entry = *self
            .find(path)
            .ok_or_else(|| ArchiveError::NotFound(path.to_owned()))?;
        let Some((info, data)) = entry.texture else {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        };
        if data.compression != Compression::GDeflate {
            return Err(ArchiveError::Unsupported(format!(
                "\"{path}\": texture data with compression {:?}",
                data.compression
            )));
        }
        if data.size as usize > 64 * 1024 || data.stored > 64 * 1024 + 64 {
            return Err(ArchiveError::TooLarge {
                what: "texture size",
                value: data.size.into(),
                limit: 64 * 1024,
            });
        }
        let end = data
            .offset
            .checked_add(data.stored.into())
            .filter(|end| *end <= self.len)
            .ok_or_else(|| {
                ArchiveError::Corrupt(format!("texture \"{path}\" is past the end of the file"))
            })?;
        debug_assert!(end >= data.offset);
        self.reader.seek(SeekFrom::Start(data.offset))?;
        let mut stored = vec![0_u8; data.stored as usize];
        self.reader.read_exact(&mut stored)?;
        let pixels = gdeflate_inflate(&stored, data.size as usize)?;
        info.texture(path, &pixels)
    }
}

impl<R: Read + Seek + Clone + Send + Sync + 'static> crate::Archive for HashFs<R> {
    fn fork(&self) -> Box<dyn crate::Archive> {
        Box::new(self.clone())
    }

    fn format(&self) -> crate::Format {
        crate::Format::HashFs(self.version)
    }

    fn exists(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    fn is_directory(&self, path: &str) -> bool {
        self.find(path).is_some_and(Entry::is_directory)
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        HashFs::read(self, path)
    }

    fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        HashFs::list(self, path)
    }

    fn read_texture(&mut self, path: &str) -> Result<Texture, ArchiveError> {
        HashFs::read_texture(self, path)
    }

    fn texture_header(&self, path: &str) -> Result<crate::TextureHeader, ArchiveError> {
        HashFs::texture_header(self, path)
    }

    fn read_large_texture(&mut self, path: &str, limit: usize) -> Result<Texture, ArchiveError> {
        HashFs::read_large_texture(self, path, limit)
    }

    fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError> {
        HashFs::walk_files(self, dir)
    }

    fn hidden_names(&self) -> usize {
        HashFs::hidden_names(self)
    }
}

pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// Inflates a zlib stream that must produce exactly `expected` bytes.
fn inflate_exact(source: impl Read, expected: usize, what: &str) -> Result<Vec<u8>, ArchiveError> {
    let mut out = Vec::with_capacity(expected);
    // One byte more than expected, so an oversized stream is noticed without
    // ever holding more than `expected + 1` bytes.
    let mut decoder = ZlibDecoder::new(source).take(expected as u64 + 1);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| ArchiveError::Corrupt(format!("{what} does not inflate: {e}")))?;
    if out.len() != expected {
        return Err(ArchiveError::Corrupt(format!(
            "{what} inflates to {} bytes{}, expected {expected}",
            out.len().min(expected),
            if out.len() > expected { " or more" } else { "" },
        )));
    }
    Ok(out)
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().expect("2 bytes"))
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

fn check_table(
    what: &'static str,
    offset: u64,
    size: u64,
    file_len: u64,
    limits: &Limits,
) -> Result<(), ArchiveError> {
    if size > limits.max_table_bytes.into() {
        return Err(ArchiveError::TooLarge {
            what,
            value: size,
            limit: limits.max_table_bytes.into(),
        });
    }
    match offset.checked_add(size) {
        Some(end) if end <= file_len => Ok(()),
        _ => Err(ArchiveError::Corrupt(format!(
            "{what} at {offset} (+{size}) is past the end of the file ({file_len})"
        ))),
    }
}

fn read_v1_table<R: Read + Seek>(
    reader: &mut R,
    len: u64,
    head: &[u8],
    count: u32,
    limits: &Limits,
) -> Result<HashMap<u64, Entry>, ArchiveError> {
    let start = u64::from(le32(head, 0x10));
    let size = u64::from(count) * V1_ENTRY_LEN as u64;
    check_table("entry table", start, size, len, limits)?;
    reader.seek(SeekFrom::Start(start))?;
    let mut raw = vec![0_u8; size as usize];
    reader.read_exact(&mut raw)?;
    let mut entries = HashMap::with_capacity(count as usize);
    let (chunks, _) = raw.as_chunks::<V1_ENTRY_LEN>();
    for chunk in chunks {
        let flags = le32(chunk, 0x10);
        let hash = le64(chunk, 0);
        let data = Data {
            offset: le64(chunk, 8),
            size: le32(chunk, 0x18),
            stored: le32(chunk, 0x1c),
            compression: if flags & 2 != 0 {
                Compression::Zlib
            } else {
                Compression::None
            },
        };
        entries.insert(
            hash,
            Entry {
                hash,
                directory: flags & 1 != 0,
                data: Some(data),
                texture: None,
            },
        );
    }
    Ok(entries)
}

fn read_v2_table<R: Read + Seek>(
    reader: &mut R,
    len: u64,
    head: &[u8],
    count: u32,
    limits: &Limits,
) -> Result<HashMap<u64, Entry>, ArchiveError> {
    let entry_block = u64::from(le32(head, 0x10));
    let meta_words = le32(head, 0x14);
    let meta_block = u64::from(le32(head, 0x18));
    let entry_offset = le64(head, 0x1c);
    let meta_offset = le64(head, 0x24);

    let entries_len = u64::from(count) * V2_ENTRY_LEN as u64;
    let meta_len = u64::from(meta_words) * 4;
    for (what, size) in [("entry table", entries_len), ("metadata table", meta_len)] {
        if size > limits.max_table_bytes.into() {
            return Err(ArchiveError::TooLarge {
                what,
                value: size,
                limit: limits.max_table_bytes.into(),
            });
        }
    }
    check_table("entry table", entry_offset, entry_block, len, limits)?;
    check_table("metadata table", meta_offset, meta_block, len, limits)?;

    let raw_entries = read_block(
        reader,
        entry_offset,
        entry_block,
        entries_len as usize,
        "entry table",
    )?;
    let raw_meta = read_block(
        reader,
        meta_offset,
        meta_block,
        meta_len as usize,
        "metadata table",
    )?;

    let mut entries = HashMap::with_capacity(count as usize);
    let (chunks, _) = raw_entries.as_chunks::<V2_ENTRY_LEN>();
    for chunk in chunks {
        let hash = le64(chunk, 0);
        let first = le32(chunk, 8) as usize;
        let words = usize::from(le16(chunk, 0x0c));
        let directory = le16(chunk, 0x0e) & 1 != 0;
        let mut data = None;
        let (mut image, mut pixels) = (None, None);
        for j in 0..words {
            let at = (first + j) * 4;
            let Some(word) = raw_meta.get(at..at + 4) else {
                return Err(ArchiveError::Corrupt(format!(
                    "entry {hash:016x} points outside the metadata table"
                )));
            };
            let word = le32(word, 0);
            let kind = word >> 24;
            let at = (word & 0x00ff_ffff) as usize * 4;
            if kind == META_IMAGE {
                if let Some(d) = raw_meta.get(at..at + 8) {
                    image = Some(ImageInfo::from_words(le32(d, 0), le32(d, 4)));
                }
                continue;
            }
            if kind >= META_TEXTURE_DATA {
                if let Some(d) = raw_meta.get(at..at + 16) {
                    pixels.get_or_insert(data_of(d));
                }
                continue;
            }
            if kind != META_PLAIN && kind != META_DIRECTORY {
                continue;
            }
            let Some(d) = raw_meta.get(at..at + 16) else {
                return Err(ArchiveError::Corrupt(format!(
                    "entry {hash:016x} descriptor is outside the metadata table"
                )));
            };
            data = Some(data_of(d));
            break;
        }
        entries.insert(
            hash,
            Entry {
                hash,
                directory,
                data,
                texture: image.zip(pixels),
            },
        );
    }
    Ok(entries)
}

/// A 16 byte data descriptor: stored size and compression, size, offset / 16.
fn data_of(d: &[u8]) -> Data {
    let d0 = le32(d, 0);
    Data {
        stored: d0 & 0x0fff_ffff,
        size: le32(d, 4) & 0x0fff_ffff,
        offset: u64::from(le32(d, 12)) * 16,
        compression: match (d0 >> 28) as u8 {
            0 => Compression::None,
            1 => Compression::Zlib,
            3 => Compression::GDeflate,
            other => Compression::Other(other),
        },
    }
}

fn read_block<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    stored: u64,
    expected: usize,
    what: &str,
) -> Result<Vec<u8>, ArchiveError> {
    reader.seek(SeekFrom::Start(offset))?;
    inflate_exact(reader.take(stored), expected, what)
}

/// Version 2 listing: `u32 count`, `count` name lengths (one byte each), then
/// the names back to back. A leading `/` marks a subdirectory. Returns the
/// listing and how many names were not valid UTF-8 (and so are left out).
fn parse_v2_listing(bytes: &[u8]) -> Result<(DirListing, usize), ArchiveError> {
    let corrupt = |why: &str| ArchiveError::Corrupt(format!("directory listing {why}"));
    if bytes.len() < 4 {
        return Ok((DirListing::default(), 0));
    }
    let count = le32(bytes, 0) as usize;
    let lengths = bytes
        .get(4..)
        .and_then(|rest| rest.get(..count))
        .ok_or_else(|| corrupt("has more names than bytes"))?;
    let mut at = 4 + count;
    let mut listing = DirListing::default();
    let mut hidden = 0;
    for &length in lengths {
        let end = at + usize::from(length);
        let name = bytes
            .get(at..end)
            .ok_or_else(|| corrupt("runs past its own end"))?;
        at = end;
        let Ok(name) = std::str::from_utf8(name) else {
            hidden += 1;
            continue;
        };
        match name.strip_prefix('/') {
            Some(dir) => listing.dirs.push(dir.to_owned()),
            None => listing.files.push(name.to_owned()),
        }
    }
    Ok((listing, hidden))
}

/// Version 1 listing: lines, a leading `*` marks a subdirectory. Lines that
/// are not valid UTF-8 are counted, not returned.
fn parse_v1_listing(bytes: &[u8]) -> (DirListing, usize) {
    let mut listing = DirListing::default();
    let mut hidden = 0;
    for line in bytes.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Ok(line) = std::str::from_utf8(line) else {
            hidden += 1;
            continue;
        };
        match line.strip_prefix('*') {
            Some(dir) if !dir.is_empty() => listing.dirs.push(dir.to_owned()),
            Some(_) => {}
            None if !line.is_empty() => listing.files.push(line.to_owned()),
            None => {}
        }
    }
    (listing, hidden)
}
