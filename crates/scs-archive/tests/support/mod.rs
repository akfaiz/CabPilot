//! Builds small HashFS archives in memory, so the reader can be tested
//! without game files. The format follows `src/hashfs.rs`.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use scs_archive::city_hash64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Plain,
    Zlib,
    /// Stored plain but flagged with this compression code (for example 3).
    Flagged(u8),
}

pub struct File {
    pub path: String,
    pub data: Vec<u8>,
    pub store: Store,
    /// Overrides the size recorded in the descriptor (to lie about it).
    pub claimed_size: Option<u32>,
    /// Overrides the data offset (in 16-byte units) in the descriptor.
    pub claimed_offset: Option<u32>,
    /// Stored like a texture: metadata of type 0x01 (image) and no plain data.
    pub texture: bool,
}

/// hash, is directory, bytes, how stored, claimed size, claimed offset, texture
type Item = (u64, bool, Vec<u8>, Store, Option<u32>, Option<u32>, bool);

#[derive(Default)]
pub struct Builder {
    pub salt: u16,
    pub files: Vec<File>,
    /// Directories that exist but whose listing is left out.
    pub hide_listing: Vec<String>,
    /// Directory entries with hand-made listing bytes.
    pub raw_listings: Vec<(String, Vec<u8>)>,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn file(mut self, path: &str, data: &[u8], store: Store) -> Self {
        self.files.push(File {
            path: path.to_owned(),
            data: data.to_vec(),
            store,
            claimed_size: None,
            claimed_offset: None,
            texture: false,
        });
        self
    }

    /// An entry stored like a texture (image metadata, no plain data).
    pub fn texture(mut self, path: &str) -> Self {
        self.files.push(File {
            path: path.to_owned(),
            data: vec![0; 16],
            store: Store::Plain,
            claimed_size: None,
            claimed_offset: None,
            texture: true,
        });
        self
    }

    /// A file whose descriptor points at `offset_units * 16` in the archive.
    pub fn misplaced_file(mut self, path: &str, data: &[u8], offset_units: u32) -> Self {
        self.files.push(File {
            path: path.to_owned(),
            data: data.to_vec(),
            store: Store::Plain,
            claimed_size: None,
            claimed_offset: Some(offset_units),
            texture: false,
        });
        self
    }

    pub fn lying_file(mut self, path: &str, data: &[u8], store: Store, claimed: u32) -> Self {
        self.files.push(File {
            path: path.to_owned(),
            data: data.to_vec(),
            store,
            claimed_size: Some(claimed),
            claimed_offset: None,
            texture: false,
        });
        self
    }

    /// Adds a directory entry for `dir` with exactly these listing bytes.
    pub fn file_listing_for(mut self, dir: &str, listing: &[u8]) -> Self {
        self.raw_listings.push((dir.to_owned(), listing.to_vec()));
        self
    }

    fn hash(&self, path: &str) -> u64 {
        if self.salt == 0 {
            city_hash64(path.as_bytes())
        } else {
            city_hash64(format!("{}{}", self.salt, path).as_bytes())
        }
    }

    /// path of directory -> (subdirectory names, file names)
    fn directories(&self) -> BTreeMap<String, (Vec<String>, Vec<String>)> {
        let mut dirs: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
        dirs.entry(String::new()).or_default();
        for file in &self.files {
            let parts: Vec<&str> = file.path.split('/').collect();
            let mut parent = String::new();
            for (i, part) in parts.iter().enumerate() {
                let is_file = i + 1 == parts.len();
                let entry = dirs.entry(parent.clone()).or_default();
                let list = if is_file { &mut entry.1 } else { &mut entry.0 };
                if !list.iter().any(|n| n == part) {
                    list.push((*part).to_owned());
                }
                if !is_file {
                    parent = if parent.is_empty() {
                        (*part).to_owned()
                    } else {
                        format!("{parent}/{part}")
                    };
                    dirs.entry(parent.clone()).or_default();
                }
            }
        }
        dirs
    }

    /// Items to store: (hash, is_directory, bytes, store, claimed size).
    fn items(&self, v2_listing: bool) -> Vec<Item> {
        let mut items = Vec::new();
        for file in &self.files {
            items.push((
                self.hash(&file.path),
                false,
                file.data.clone(),
                file.store,
                file.claimed_size,
                file.claimed_offset,
                file.texture,
            ));
        }
        for (dir, (subdirs, files)) in self.directories() {
            if self.hide_listing.contains(&dir) {
                continue;
            }
            let bytes = if v2_listing {
                let mut names: Vec<String> = subdirs.iter().map(|d| format!("/{d}")).collect();
                names.extend(files.iter().cloned());
                let mut out = (names.len() as u32).to_le_bytes().to_vec();
                out.extend(names.iter().map(|n| n.len() as u8));
                for n in &names {
                    out.extend(n.as_bytes());
                }
                out
            } else {
                let mut text = String::new();
                for d in &subdirs {
                    text.push_str(&format!("*{d}\n"));
                }
                for f in &files {
                    text.push_str(&format!("{f}\n"));
                }
                text.into_bytes()
            };
            items.push((self.hash(&dir), true, bytes, Store::Zlib, None, None, false));
        }
        for (dir, bytes) in &self.raw_listings {
            items.push((
                self.hash(dir),
                true,
                bytes.clone(),
                Store::Zlib,
                None,
                None,
                false,
            ));
        }
        items.sort_by_key(|i| i.0);
        items
    }

    pub fn build_v2(&self) -> Vec<u8> {
        let items = self.items(true);
        let mut body: Vec<u8> = Vec::new();
        let header_len = 0x2c;
        let mut entries = Vec::new();
        let mut meta: Vec<u32> = Vec::new();
        for (hash, dir, bytes, store, claimed, at, texture) in &items {
            let (stored, code) = match store {
                Store::Plain => (bytes.clone(), 0_u32),
                Store::Zlib => (zlib(bytes), 1),
                Store::Flagged(c) => (bytes.clone(), u32::from(*c)),
            };
            while !(header_len + body.len()).is_multiple_of(16) {
                body.push(0);
            }
            let offset = (header_len + body.len()) as u32 / 16;
            body.extend(&stored);
            let first = meta.len() as u32;
            let desc_at = first + 1;
            let kind = if *texture {
                0x01
            } else if *dir {
                0x81
            } else {
                0x80
            };
            meta.push((kind << 24) | desc_at);
            meta.push(stored.len() as u32 | (code << 28));
            meta.push(claimed.unwrap_or(bytes.len() as u32));
            meta.push(0);
            meta.push(at.unwrap_or(offset));
            let mut e = Vec::new();
            e.extend(hash.to_le_bytes());
            e.extend(first.to_le_bytes());
            e.extend(1_u16.to_le_bytes());
            e.extend(u16::from(*dir).to_le_bytes());
            entries.push(e);
        }
        let entry_raw: Vec<u8> = entries.concat();
        let meta_raw: Vec<u8> = meta.iter().flat_map(|w| w.to_le_bytes()).collect();
        let entry_block = zlib(&entry_raw);
        let meta_block = zlib(&meta_raw);
        while !(header_len + body.len()).is_multiple_of(16) {
            body.push(0);
        }
        let entry_offset = (header_len + body.len()) as u64;
        body.extend(&entry_block);
        let meta_offset = (header_len + body.len()) as u64;
        body.extend(&meta_block);

        let mut out = Vec::new();
        out.extend(b"SCS#");
        out.extend(2_u16.to_le_bytes());
        out.extend(self.salt.to_le_bytes());
        out.extend(b"CITY");
        out.extend((items.len() as u32).to_le_bytes());
        out.extend((entry_block.len() as u32).to_le_bytes());
        out.extend((meta.len() as u32).to_le_bytes());
        out.extend((meta_block.len() as u32).to_le_bytes());
        out.extend(entry_offset.to_le_bytes());
        out.extend(meta_offset.to_le_bytes());
        assert_eq!(out.len(), header_len);
        out.extend(body);
        out
    }

    pub fn build_v1(&self) -> Vec<u8> {
        let items = self.items(false);
        let header_len = 0x14;
        let mut body: Vec<u8> = Vec::new();
        let mut entries = Vec::new();
        for (hash, dir, bytes, store, claimed, at, _texture) in &items {
            let (stored, compressed) = match store {
                Store::Zlib => (zlib(bytes), true),
                _ => (bytes.clone(), false),
            };
            let offset = (header_len + body.len()) as u64;
            body.extend(&stored);
            let mut e = Vec::new();
            e.extend(hash.to_le_bytes());
            e.extend(at.map_or(offset, |u| u64::from(u) * 16).to_le_bytes());
            e.extend((u32::from(*dir) | (u32::from(compressed) << 1)).to_le_bytes());
            e.extend(0_u32.to_le_bytes());
            e.extend(claimed.unwrap_or(bytes.len() as u32).to_le_bytes());
            e.extend((stored.len() as u32).to_le_bytes());
            entries.push(e);
        }
        let table_at = (header_len + body.len()) as u32;
        let mut out = Vec::new();
        out.extend(b"SCS#");
        out.extend(1_u16.to_le_bytes());
        out.extend(self.salt.to_le_bytes());
        out.extend(b"CITY");
        out.extend((items.len() as u32).to_le_bytes());
        out.extend(table_at.to_le_bytes());
        out.extend(body);
        out.extend(entries.concat());
        out
    }
}

pub fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).expect("in-memory write");
    encoder.finish().expect("in-memory finish")
}
