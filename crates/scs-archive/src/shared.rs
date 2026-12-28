//! One open file for several readers.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// An open file. Its clones read the same file, each at a place of its own, so that
/// threads can read an archive side by side without opening it again.
#[derive(Clone, Debug)]
pub struct SharedFile {
    file: Arc<Mutex<File>>,
    at: u64,
}

impl SharedFile {
    pub fn new(file: File) -> Self {
        Self {
            file: Arc::new(Mutex::new(file)),
            at: 0,
        }
    }

    /// Every use begins with a seek, so one that failed halfway does no harm.
    fn file(&self) -> MutexGuard<'_, File> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Read for SharedFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = {
            let mut file = self.file();
            file.seek(SeekFrom::Start(self.at))?;
            file.read(out)?
        };
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for SharedFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(_) => Some(self.file().seek(to)?),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_read_the_same_file_each_at_its_own_place() {
        let path = std::env::temp_dir().join(format!("cabpilot-shared-{}", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let mut one = SharedFile::new(File::open(&path).unwrap());
        let mut two = one.clone();
        let read = |file: &mut SharedFile| {
            let mut out = [0; 3];
            file.read_exact(&mut out).unwrap();
            out
        };
        assert_eq!(&read(&mut one), b"012");
        assert_eq!(two.seek(SeekFrom::End(-3)).unwrap(), 7);
        assert_eq!(&read(&mut one), b"345");
        assert_eq!(&read(&mut two), b"789");
        assert_eq!(two.seek(SeekFrom::Current(-9)).unwrap(), 1);
        assert_eq!(&read(&mut two), b"123");
        assert!(two.seek(SeekFrom::Current(-9)).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
