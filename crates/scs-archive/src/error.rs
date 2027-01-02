use std::fmt;
use std::io;

/// Why an archive or an entry could not be read.
#[derive(Debug)]
pub enum ArchiveError {
    /// The operating system refused a read or seek.
    Io(io::Error),
    /// The file does not start with the `SCS#` magic.
    NotHashFs,
    /// A HashFS version this reader does not know.
    UnsupportedVersion(u16),
    /// Paths are hashed with something other than CityHash64.
    UnsupportedHashMethod(u32),
    /// The entry is stored with a compression method this reader lacks.
    UnsupportedCompression(u8),
    /// A value in the file is impossible; `what` says which.
    Corrupt(String),
    /// A value in the file exceeds a configured limit.
    TooLarge {
        what: &'static str,
        value: u64,
        limit: u64,
    },
    /// A ZIP entry is encrypted. Entries whose data is encrypted are never read.
    Encrypted(String),
    /// A ZIP feature this reader does not handle.
    Unsupported(String),
    /// The entry has no plain data: HashFS stores textures as separate mip
    /// levels, which this reader does not assemble (map extraction does not
    /// need textures).
    NoPlainData(String),
    /// No entry with this path.
    NotFound(String),
    /// The path names a directory where a file was expected, or the reverse.
    WrongKind(String),
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "read failed: {e}"),
            Self::NotHashFs => write!(f, "not a HashFS archive (missing SCS# header)"),
            Self::UnsupportedVersion(v) => write!(f, "HashFS version {v} is not supported"),
            Self::UnsupportedHashMethod(m) => {
                write!(f, "path hash method 0x{m:08x} is not supported")
            }
            Self::UnsupportedCompression(c) => {
                write!(f, "compression method {c} is not supported")
            }
            Self::Encrypted(path) => write!(f, "\"{path}\" is encrypted and is not read"),
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Corrupt(what) => write!(f, "archive is damaged: {what}"),
            Self::TooLarge { what, value, limit } => {
                write!(f, "{what} is {value}, over the limit of {limit}")
            }
            Self::NoPlainData(path) => {
                write!(
                    f,
                    "\"{path}\" is stored as texture mip levels, not as a plain file"
                )
            }
            Self::NotFound(path) => write!(f, "no entry named \"{path}\""),
            Self::WrongKind(path) => write!(f, "\"{path}\" is not the kind of entry expected"),
        }
    }
}

impl ArchiveError {
    /// Whether the file itself is the reason, so that trying again gives the same answer. The system refusing to read
    /// it, as while another program holds it, is not.
    #[must_use]
    pub fn is_of_the_file(&self) -> bool {
        match self {
            Self::Io(e) => matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::InvalidData
                    | io::ErrorKind::InvalidInput
            ),
            _ => true,
        }
    }
}

impl std::error::Error for ArchiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
