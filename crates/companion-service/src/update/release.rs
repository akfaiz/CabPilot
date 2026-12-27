//! Which release to offer: what a version is, which one is newer, and the file of a release that fits this system.
//!
//! The Android app has the same rules (`ReleaseFeed.kt`). Both read `docs/protocol/fixtures/releases.json`.

use std::fmt;

use serde::Deserialize;

/// The most an update may be: about ten times the largest file of a release.
pub(super) const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Where the releases are. An answer never says where to download from: the addresses are made here.
const RELEASES: &str = "https://github.com/akfaiz/CabPilot/releases";
const API: &str = "https://api.github.com/repos/akfaiz/CabPilot/releases";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Alpha,
    Beta,
    Candidate,
    Release,
}

/// `MAJOR.MINOR.PATCH`, or one before it such as `0.2.0-beta.1`. The fields are in the order that decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Version {
    major: u32,
    minor: u32,
    patch: u32,
    stage: Stage,
    number: u32,
}

impl Version {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let (release, before) = match text.split_once('-') {
            Some((release, before)) => (release, Some(before)),
            None => (text, None),
        };
        let mut parts = release.split('.').map(number);
        let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
        if parts.next().is_some() {
            return None;
        }
        let (stage, number) = match before {
            None => (Stage::Release, 0),
            Some(before) => {
                let (word, count) = before.split_once('.')?;
                let stage = match word {
                    "alpha" => Stage::Alpha,
                    "beta" => Stage::Beta,
                    "rc" => Stage::Candidate,
                    _ => return None,
                };
                (stage, number(count)?)
            }
        };
        Some(Self {
            major,
            minor,
            patch,
            stage,
            number,
        })
    }

    fn is_release(self) -> bool {
        self.stage == Stage::Release
    }

    /// The address that answers with what this version may be offered. A release follows the releases; a version
    /// before one also follows those like it.
    pub(super) fn feed(self) -> String {
        if self.is_release() {
            format!("{API}/latest")
        } else {
            format!("{API}?per_page=10")
        }
    }
}

/// Digits only: `parse` alone would take a sign.
fn number(text: &str) -> Option<u32> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        let word = match self.stage {
            Stage::Release => return Ok(()),
            Stage::Alpha => "alpha",
            Stage::Beta => "beta",
            Stage::Candidate => "rc",
        };
        write!(f, "-{word}.{}", self.number)
    }
}

/// A newer version and the file of it for this system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Offer {
    pub(super) version: Version,
    pub(super) file: String,
    pub(super) size: u64,
    pub(super) sha256: [u8; 32],
}

impl Offer {
    pub(super) fn url(&self) -> String {
        format!("{RELEASES}/download/v{}/{}", self.version, self.file)
    }
}

/// The page of a version, with what is new in it.
pub fn release_page(version: &str) -> String {
    format!("{RELEASES}/tag/v{version}")
}

/// The answer is not one of the releases API, or a file in it cannot be checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unreadable;

#[derive(Deserialize)]
#[serde(untagged)]
enum Answer {
    List(Vec<Release>),
    One(Release),
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

/// The newest version in `answer` that is newer than `installed` and has the file `name` gives for it.
pub(super) fn newest(
    answer: &[u8],
    installed: Version,
    name: impl Fn(Version) -> String,
) -> Result<Option<Offer>, Unreadable> {
    let releases = match serde_json::from_slice(answer).map_err(|_| Unreadable)? {
        Answer::List(releases) => releases,
        Answer::One(release) => vec![release],
    };
    let mut newest: Option<(Version, &Asset)> = None;
    for release in &releases {
        let Some(version) = release.tag_name.strip_prefix('v').and_then(Version::parse) else {
            continue;
        };
        let before_release = release.prerelease || !version.is_release();
        if release.draft || (before_release && installed.is_release()) {
            continue;
        }
        if version <= installed || newest.is_some_and(|(found, _)| version <= found) {
            continue;
        }
        let name = name(version);
        if let Some(asset) = release.assets.iter().find(|asset| asset.name == name) {
            newest = Some((version, asset));
        }
    }
    let Some((version, asset)) = newest else {
        return Ok(None);
    };
    if asset.size == 0 || asset.size > MAX_FILE_BYTES {
        return Err(Unreadable);
    }
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .and_then(from_hex)
        .ok_or(Unreadable)?;
    Ok(Some(Offer {
        version,
        file: asset.name.clone(),
        size: asset.size,
        sha256,
    }))
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let text = text.as_bytes();
    if text.len() != 64 {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let mut bytes = [0; 32];
    for (byte, pair) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = u8::try_from(digit(pair[0])? * 16 + digit(pair[1])?).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../docs/protocol/fixtures/releases.json"
        ))
        .unwrap()
    }

    fn texts(value: &Value) -> Vec<&str> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|text| text.as_str().unwrap())
            .collect()
    }

    #[test]
    fn versions_are_read_and_ordered_as_the_fixture_says() {
        let fixture = fixture();
        let ascending = texts(&fixture["ascending"]);
        let versions: Vec<_> = ascending
            .iter()
            .map(|text| Version::parse(text).unwrap())
            .collect();
        assert!(versions.windows(2).all(|pair| pair[0] < pair[1]));
        for (version, text) in versions.iter().zip(&ascending) {
            assert_eq!(version.to_string(), *text);
        }
        for text in texts(&fixture["notVersions"]) {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
        // The version this is built as must be one, or it could never update.
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn a_release_is_offered_as_the_fixture_says() {
        let fixture = fixture();
        let file = fixture["file"].as_str().unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let installed = Version::parse(case["installed"].as_str().unwrap()).unwrap();
            let answer = serde_json::to_vec(&case["answer"]).unwrap();
            let name = |version: Version| file.replace("{version}", &version.to_string());
            let found = match newest(&answer, installed, name) {
                Err(Unreadable) => Value::from("unreadable"),
                Ok(offer) => offer.map_or(Value::Null, |offer| {
                    assert_eq!((offer.size, offer.sha256), (1000, [0xab; 32]));
                    assert_eq!(offer.file, name(offer.version));
                    Value::from(offer.version.to_string())
                }),
            };
            assert_eq!(found, case["offer"], "{}", case["name"]);
        }
    }

    #[test]
    fn the_addresses_are_made_from_the_version_alone() {
        let beta = Version::parse("0.2.0-beta.1").unwrap();
        assert!(beta.feed().ends_with("/releases?per_page=10"));
        let version = Version::parse("0.2.0").unwrap();
        assert!(version.feed().ends_with("/releases/latest"));
        let offer = Offer {
            version,
            file: "x.exe".to_owned(),
            size: 1,
            sha256: [0; 32],
        };
        assert_eq!(
            offer.url(),
            "https://github.com/akfaiz/CabPilot/releases/download/v0.2.0/x.exe"
        );
        assert_eq!(
            release_page("0.2.0"),
            "https://github.com/akfaiz/CabPilot/releases/tag/v0.2.0"
        );
    }
}
