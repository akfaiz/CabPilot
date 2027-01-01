//! Map packages that paired devices may download (`docs/protocol/map-package.md`,
//! vector `.pmtiles`): a catalog of what is available, and the HTTP range and
//! ETag rules for serving a large file that a tablet may fetch in several attempts.
//!
//! A request names a map by its id. The id only ever **selects among entries
//! the catalog found itself**; it is never joined into a path, so no id can
//! reach a file the catalog did not list.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use cabpilot_protocol::messages::ProfileRef;
use serde::Serialize;

/// Suffix of a package file; its manifest is `<name>.pmtiles.manifest.json`.
pub const PACKAGE_SUFFIX: &str = ".pmtiles";
/// Suffix added to a package's name to name its manifest.
pub const MANIFEST_SUFFIX: &str = ".manifest.json";
/// The manifest `schemaVersion` of a vector package (`map-package.md`). A
/// manifest of any other version is not listed.
pub const SCHEMA_VERSION: u32 = 1;

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_ID_CHARS: usize = 200;
/// A profile's id is its name as hex, so it is at most twice the name's bytes.
const MAX_PROFILE_CHARS: usize = 200;

/// What a device is told about an available map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapSummary {
    pub map_id: String,
    /// The package format: always 3 today (`map-package.md`). A client that
    /// does not know the number must skip the entry.
    pub schema_version: u32,
    /// The identity of the mods and files it was built from.
    pub source_map_id: String,
    /// The game profile the package was built for.
    pub profile: ProfileRef,
    pub game: Option<String>,
    pub module: Option<String>,
    pub package_size: u64,
    /// SHA-256 of the package file, lowercase hex. Also the package's ETag.
    pub sha256: String,
    /// When the package file was written, in Unix milliseconds. It tells which
    /// of a profile's packages is the newest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub built_ms: Option<u64>,
    /// Its layers are not those this version builds, so it should be built
    /// again. Absent when the catalog was not told which those are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
}

/// One map the server can hand out.
#[derive(Clone, Debug)]
pub struct MapEntry {
    pub summary: MapSummary,
    /// The manifest file's bytes, served as they are.
    pub manifest: Vec<u8>,
    /// The package file.
    pub package: PathBuf,
}

/// Where the server finds maps.
pub trait MapCatalog: Send + Sync + fmt::Debug {
    /// Every map that is available now.
    fn list(&self) -> Vec<MapEntry>;

    /// The map with this id, if it is available.
    fn find(&self, map_id: &str) -> Option<MapEntry> {
        self.list().into_iter().find(|e| e.summary.map_id == map_id)
    }
}

/// A server with no maps.
#[derive(Debug, Default)]
pub struct NoMaps;

impl MapCatalog for NoMaps {
    fn list(&self) -> Vec<MapEntry> {
        Vec::new()
    }
}

/// The maps in one folder: each `<name>.pmtiles` with its
/// `<name>.pmtiles.manifest.json`. The folder is read on every request, so a
/// package finished by the builder (which publishes by renaming) shows up at
/// once and one that is removed disappears.
#[derive(Debug)]
pub struct FolderMaps {
    dir: PathBuf,
    layer_revision: Option<u32>,
}

impl FolderMaps {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            layer_revision: None,
        }
    }

    /// Say of each map whether it has the layers of this `revision`, the one
    /// the builder writes now.
    #[must_use]
    pub fn with_layer_revision(mut self, revision: u32) -> Self {
        self.layer_revision = Some(revision);
        self
    }
}

impl MapCatalog for FolderMaps {
    fn list(&self) -> Vec<MapEntry> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<MapEntry> = read
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let package = name.strip_suffix(MANIFEST_SUFFIX)?;
                package.ends_with(PACKAGE_SUFFIX).then_some(())?;
                entry_from(&self.dir, package, self.layer_revision)
            })
            .collect();
        entries.sort_by(|a, b| a.summary.map_id.cmp(&b.summary.map_id));
        entries.dedup_by(|a, b| a.summary.map_id == b.summary.map_id);
        entries
    }
}

/// When a file was written, in Unix milliseconds.
fn written_ms(path: &Path) -> Option<u64> {
    let time = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    u64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// A regular file (not a link) of at most `limit` bytes.
fn plain_file_len(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    meta.is_file().then_some(meta.len())
}

fn entry_from(dir: &Path, package_name: &str, layer_revision: Option<u32>) -> Option<MapEntry> {
    let manifest_path = dir.join(format!("{package_name}{MANIFEST_SUFFIX}"));
    if plain_file_len(&manifest_path)? > MAX_MANIFEST_BYTES {
        return None;
    }
    let manifest = fs::read(&manifest_path).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&manifest).ok()?;
    if json.get("schemaVersion")?.as_u64()? != u64::from(SCHEMA_VERSION) {
        return None;
    }
    let map_id = json.get("mapId")?.as_str()?.to_owned();
    if map_id.is_empty()
        || map_id.chars().count() > MAX_ID_CHARS
        || map_id.chars().any(char::is_control)
    {
        return None;
    }
    let sha256 = json.get("sha256")?.as_str()?.to_owned();
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let package_size = json.get("packageSize")?.as_u64()?;
    let package = dir.join(package_name);
    // The file must be there and be the size the manifest says; its digest is
    // not recomputed per request (the client checks it).
    if plain_file_len(&package)? != package_size {
        return None;
    }
    let source_map_id = json
        .get("sourceMapId")?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_ID_CHARS && !s.chars().any(char::is_control))?
        .to_owned();
    let profile = {
        let profile = json.get("profile")?;
        let field = |key: &str| {
            profile
                .get(key)?
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.chars().count() <= MAX_PROFILE_CHARS
                        && !s.chars().any(char::is_control)
                })
                .map(str::to_owned)
        };
        ProfileRef {
            id: field("id")?,
            name: field("name")?,
        }
    };
    let text = |key: &str| {
        json.get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| s.chars().count() <= 64 && !s.chars().any(char::is_control))
            .map(str::to_owned)
    };
    Some(MapEntry {
        summary: MapSummary {
            map_id,
            schema_version: SCHEMA_VERSION,
            source_map_id,
            profile,
            game: text("game"),
            module: text("module"),
            package_size,
            sha256,
            built_ms: written_ms(&package),
            outdated: layer_revision.map(|now| {
                json.get("layerSchemaRevision")
                    .and_then(serde_json::Value::as_u64)
                    != Some(u64::from(now))
            }),
        },
        manifest,
        package,
    })
}

/// What a `Range` header asks for, against a file of a known size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeOutcome {
    /// No usable range: send the whole file.
    Whole,
    /// Bytes `start..=end` (both inside the file).
    Partial { start: u64, end: u64 },
    /// A well-formed range that lies outside the file: answer 416.
    Unsatisfiable,
}

/// Reads a `Range` header value. Only one `bytes` range is served: a header
/// that is not understood, names another unit, or asks for several ranges is
/// ignored and the whole file is sent, which HTTP allows.
#[must_use]
pub fn parse_range(header: &str, size: u64) -> RangeOutcome {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return RangeOutcome::Whole;
    };
    if spec.contains(',') {
        return RangeOutcome::Whole;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return RangeOutcome::Whole;
    };
    let number = |s: &str| {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok())
    };
    match (number(first.trim()), number(last.trim())) {
        // "a-b"
        (Some(Some(a)), Some(Some(b))) => {
            if a > b {
                RangeOutcome::Whole
            } else if a >= size {
                RangeOutcome::Unsatisfiable
            } else {
                RangeOutcome::Partial {
                    start: a,
                    end: b.min(size - 1),
                }
            }
        }
        // "a-"
        (Some(Some(a)), None) if last.trim().is_empty() => {
            if a >= size {
                RangeOutcome::Unsatisfiable
            } else {
                RangeOutcome::Partial {
                    start: a,
                    end: size - 1,
                }
            }
        }
        // "-n": the last n bytes
        (None, Some(Some(n))) if first.trim().is_empty() => {
            if n == 0 || size == 0 {
                RangeOutcome::Unsatisfiable
            } else {
                RangeOutcome::Partial {
                    start: size.saturating_sub(n),
                    end: size - 1,
                }
            }
        }
        // A number too large for u64 in a first or last position is a range
        // beyond any file; anything else is not a range at all.
        (Some(None), _)
            if last.trim().is_empty() || last.trim().bytes().all(|b| b.is_ascii_digit()) =>
        {
            RangeOutcome::Unsatisfiable
        }
        _ => RangeOutcome::Whole,
    }
}

/// The ETag of a package: its SHA-256 in quotes (a strong validator).
#[must_use]
pub fn etag(sha256: &str) -> String {
    format!("\"{sha256}\"")
}

/// Whether an `If-None-Match` / `If-Range` value names this ETag: `*` or any
/// of a comma-separated list of entity tags (weak tags compared by their
/// opaque part, as `If-None-Match` does).
#[must_use]
pub fn etag_listed(header: &str, etag: &str) -> bool {
    header.split(',').map(str::trim).any(|candidate| {
        candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == etag
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use RangeOutcome::{Partial, Unsatisfiable, Whole};

    #[test]
    fn ranges_are_clipped_to_the_file() {
        assert_eq!(parse_range("bytes=0-9", 100), Partial { start: 0, end: 9 });
        assert_eq!(
            parse_range("bytes=90-500", 100),
            Partial { start: 90, end: 99 }
        );
        assert_eq!(
            parse_range("bytes=99-99", 100),
            Partial { start: 99, end: 99 }
        );
        assert_eq!(
            parse_range("bytes=40-", 100),
            Partial { start: 40, end: 99 }
        );
        assert_eq!(
            parse_range("bytes=-10", 100),
            Partial { start: 90, end: 99 }
        );
        assert_eq!(
            parse_range("bytes=-500", 100),
            Partial { start: 0, end: 99 }
        );
        assert_eq!(
            parse_range(" bytes= 5 - 7 ", 100),
            Partial { start: 5, end: 7 }
        );
    }

    #[test]
    fn ranges_outside_the_file_are_unsatisfiable() {
        assert_eq!(parse_range("bytes=100-", 100), Unsatisfiable);
        assert_eq!(parse_range("bytes=100-120", 100), Unsatisfiable);
        assert_eq!(parse_range("bytes=-0", 100), Unsatisfiable);
        assert_eq!(parse_range("bytes=0-", 0), Unsatisfiable);
        assert_eq!(parse_range("bytes=-5", 0), Unsatisfiable);
        // Too large for a u64 is far past any file.
        assert_eq!(
            parse_range("bytes=99999999999999999999999-", 100),
            Unsatisfiable
        );
    }

    #[test]
    fn what_is_not_a_single_byte_range_is_ignored_and_the_whole_file_is_sent() {
        for header in [
            "",
            "bytes",
            "bytes=",
            "bytes=-",
            "bytes=a-b",
            "bytes=5",
            "bytes=9-3",
            "bytes=1-2,5-6",
            "items=0-9",
            "bytes=+1-5",
            "bytes=1--5",
            "bytes=0x1-5",
            "BYTES=0-9",
        ] {
            assert_eq!(parse_range(header, 100), Whole, "{header:?}");
        }
    }

    #[test]
    fn a_range_never_runs_past_the_file_for_any_numbers() {
        for size in [1u64, 2, 99, 100] {
            for a in [0u64, 1, 50, 99, 100, u64::MAX] {
                for b in [0u64, 1, 50, 99, 100, u64::MAX] {
                    if let Partial { start, end } = parse_range(&format!("bytes={a}-{b}"), size) {
                        assert!(start <= end && end < size, "{a}-{b} of {size}");
                    }
                }
            }
        }
    }

    #[test]
    fn etags_match_exactly_in_lists_and_with_wildcards() {
        let tag = etag("ab12");
        assert_eq!(tag, "\"ab12\"");
        assert!(etag_listed("\"ab12\"", &tag));
        assert!(etag_listed("\"zz\", \"ab12\"", &tag));
        assert!(etag_listed("W/\"ab12\"", &tag));
        assert!(etag_listed("*", &tag));
        assert!(!etag_listed("\"ab13\"", &tag));
        assert!(!etag_listed("ab12", &tag));
        assert!(!etag_listed("", &tag));
    }
}
