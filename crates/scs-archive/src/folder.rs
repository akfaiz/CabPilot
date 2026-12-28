//! A mod that is an unpacked folder, served as an archive.
//!
//! The folder is untrusted like any archive. It is listed once, when it is
//! opened, with the number of entries and the depth bounded. A link anywhere
//! inside (a symbolic link or a junction) refuses the whole folder, so nothing
//! outside it can be read through it, and so does anything that is neither a
//! file nor a folder.
//!
//! Names are served in lower case, as the game writes its paths, so a mod
//! written on Windows with capitals is found. ASSUMPTION: the game looks files
//! up in a folder without regard to case. Two names that differ only in case
//! refuse the folder.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::error::ArchiveError;
use crate::hashfs::{DirListing, Limits, join};
use crate::{Archive, Format};

/// The most folders inside one another; the game's own paths are far shallower.
const MAX_DEPTH: usize = 32;

/// One file of a folder, as [`scan_folder`] lists it.
#[derive(Clone, Debug)]
pub struct FolderFile {
    /// The path inside the folder, with `/` and in lower case.
    pub path: String,
    /// Where the file is on disk.
    pub file: PathBuf,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Default)]
struct Scan {
    files: BTreeMap<String, FolderFile>,
    /// directory path -> (subdirectory names, file names)
    dirs: HashMap<String, (BTreeSet<String>, BTreeSet<String>)>,
    /// entries left out because their names are not UTF-8
    skipped: usize,
}

fn scan(root: &Path, limits: Limits) -> Result<Scan, ArchiveError> {
    let mut out = Scan::default();
    out.dirs.insert(String::new(), Default::default());
    let mut pending = vec![(root.to_path_buf(), String::new(), 0)];
    let mut entries = 0_u64;
    while let Some((dir, at, depth)) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            entries += 1;
            if entries > u64::from(limits.max_entries) {
                return Err(ArchiveError::TooLarge {
                    what: "entry count",
                    value: entries,
                    limit: limits.max_entries.into(),
                });
            }
            let Some(name) = entry.file_name().to_str().map(str::to_lowercase) else {
                out.skipped += 1;
                continue;
            };
            let path = join(&at, &name);
            // Neither of these two follows a link.
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err(ArchiveError::Unsupported(format!("\"{path}\" is a link")));
            }
            let node = out.dirs.entry(at.clone()).or_default();
            let fresh = if kind.is_dir() {
                node.0.insert(name.clone()) && !node.1.contains(&name)
            } else if kind.is_file() {
                node.1.insert(name.clone()) && !node.0.contains(&name)
            } else {
                return Err(ArchiveError::Unsupported(format!(
                    "\"{path}\" is not a file or a folder"
                )));
            };
            if !fresh {
                return Err(ArchiveError::Unsupported(format!(
                    "two names differ only in case: \"{path}\""
                )));
            }
            if kind.is_dir() {
                if depth == MAX_DEPTH {
                    return Err(ArchiveError::TooLarge {
                        what: "folder depth",
                        value: depth as u64 + 1,
                        limit: MAX_DEPTH as u64,
                    });
                }
                out.dirs.entry(path.clone()).or_default();
                pending.push((entry.path(), path, depth + 1));
            } else {
                let meta = entry.metadata()?;
                out.files.insert(
                    path.clone(),
                    FolderFile {
                        path,
                        file: entry.path(),
                        len: meta.len(),
                        modified: meta.modified().ok(),
                    },
                );
            }
        }
    }
    Ok(out)
}

/// Every file of the folder at `root`, sorted by path, without reading any.
pub fn scan_folder(root: &Path, limits: Limits) -> Result<Vec<FolderFile>, ArchiveError> {
    Ok(scan(root, limits)?.files.into_values().collect())
}

/// An opened folder.
#[derive(Clone, Debug)]
pub struct FolderFs {
    scan: Arc<Scan>,
    limits: Limits,
}

impl FolderFs {
    pub fn open_with(root: &Path, limits: Limits) -> Result<Self, ArchiveError> {
        Ok(Self {
            scan: Arc::new(scan(root, limits)?),
            limits,
        })
    }
}

fn key(path: &str) -> String {
    path.trim_matches('/').to_lowercase()
}

impl Archive for FolderFs {
    fn fork(&self) -> Box<dyn Archive> {
        Box::new(self.clone())
    }

    fn format(&self) -> Format {
        Format::Folder
    }

    fn exists(&self, path: &str) -> bool {
        let path = key(path);
        self.scan.files.contains_key(&path) || self.scan.dirs.contains_key(&path)
    }

    fn is_directory(&self, path: &str) -> bool {
        self.scan.dirs.contains_key(&key(path))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        let key = key(path);
        let Some(found) = self.scan.files.get(&key) else {
            return Err(if self.scan.dirs.contains_key(&key) {
                ArchiveError::WrongKind(path.to_owned())
            } else {
                ArchiveError::NotFound(path.to_owned())
            });
        };
        // It may have changed since the folder was listed.
        let meta = fs::symlink_metadata(&found.file)?;
        if !meta.is_file() {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        }
        let limit = u64::from(self.limits.max_entry_bytes);
        let too_large = |value| ArchiveError::TooLarge {
            what: "entry size",
            value,
            limit,
        };
        if meta.len() > limit {
            return Err(too_large(meta.len()));
        }
        let mut out = Vec::with_capacity(meta.len() as usize);
        File::open(&found.file)?
            .take(limit + 1)
            .read_to_end(&mut out)?;
        if out.len() as u64 > limit {
            return Err(too_large(out.len() as u64));
        }
        Ok(out)
    }

    fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        let key = key(path);
        match self.scan.dirs.get(&key) {
            Some((dirs, files)) => Ok(DirListing {
                dirs: dirs.iter().cloned().collect(),
                files: files.iter().cloned().collect(),
            }),
            None if self.scan.files.contains_key(&key) => {
                Err(ArchiveError::WrongKind(path.to_owned()))
            }
            None => Err(ArchiveError::NotFound(path.to_owned())),
        }
    }

    fn hidden_names(&self) -> usize {
        self.scan.skipped
    }

    fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError> {
        let dir = key(dir);
        if !self.scan.dirs.contains_key(&dir) {
            return Err(ArchiveError::NotFound(dir));
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let found: Vec<String> = (self.scan.files.keys())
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
        Ok(found)
    }
}
