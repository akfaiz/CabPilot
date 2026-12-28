//! One subdirectory of an archive, served as if it were the archive's root.
//!
//! The game can mount a mod archive "with a requested subdirectory": only the
//! files below that folder are visible, with the folder name removed from their
//! paths. ProMods does this for its DLC support package (`dlc_krone/def/...`
//! appears as `def/...`). The game log names the subdirectory but not the
//! contents, so the view must come from the archive itself.

use scs_archive::{Archive, ArchiveError, DirListing, Format};

/// Is `name` a single, plain folder name? Anything with a separator, a dot
/// segment or an unusual character is refused so a log line can never reach
/// outside the folder it names.
pub fn valid_subdir(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub(crate) struct SubdirView {
    inner: Box<dyn Archive>,
    prefix: String,
}

impl SubdirView {
    /// The view of `subdir` inside `inner`. Fails when the folder is not a
    /// valid name or does not exist in the archive.
    pub(crate) fn new(inner: Box<dyn Archive>, subdir: &str) -> Result<Self, ArchiveError> {
        if !valid_subdir(subdir) {
            return Err(ArchiveError::NotFound(format!("subdirectory {subdir:?}")));
        }
        if !inner.is_directory(subdir) {
            return Err(ArchiveError::NotFound(subdir.to_owned()));
        }
        Ok(Self {
            inner,
            prefix: subdir.to_owned(),
        })
    }

    fn full(&self, path: &str) -> String {
        let path = path.trim_matches('/');
        if path.is_empty() {
            self.prefix.clone()
        } else {
            format!("{}/{path}", self.prefix)
        }
    }
}

impl Archive for SubdirView {
    fn fork(&self) -> Box<dyn Archive> {
        Box::new(Self {
            inner: self.inner.fork(),
            prefix: self.prefix.clone(),
        })
    }

    fn format(&self) -> Format {
        self.inner.format()
    }

    fn exists(&self, path: &str) -> bool {
        self.inner.exists(&self.full(path))
    }

    fn is_directory(&self, path: &str) -> bool {
        self.inner.is_directory(&self.full(path))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        if path.trim_matches('/').is_empty() {
            return Err(ArchiveError::WrongKind(path.to_owned()));
        }
        let full = self.full(path);
        self.inner.read(&full)
    }

    fn read_texture(&mut self, path: &str) -> Result<scs_archive::Texture, ArchiveError> {
        let full = self.full(path);
        self.inner.read_texture(&full)
    }

    fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        let full = self.full(path);
        self.inner.list(&full)
    }

    fn walk_files(&mut self, dir: &str) -> Result<Vec<String>, ArchiveError> {
        let full = self.full(dir);
        let strip = format!("{}/", self.prefix);
        let files = self.inner.walk_files(&full)?;
        Ok(files
            .into_iter()
            .filter_map(|f| f.strip_prefix(&strip).map(str::to_owned))
            .collect())
    }

    fn hidden_names(&self) -> usize {
        self.inner.hidden_names()
    }
}
