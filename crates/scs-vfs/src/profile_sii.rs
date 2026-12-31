//! Reads a profile's name and active mods from its `profile.sii`, read-only.
//!
//! The game writes `profile.sii` either as plain text (`SiiNunit`) or in the
//! `ScsC` container: a 56-byte header, then the text compressed with zlib and
//! encrypted with AES-256-CBC. The key is the same in every installation of
//! the game and is published by the tools that read these files. This module
//! only **reads**: it has no encryption, never writes a profile, and takes only
//! two things from the text, the profile name and `active_mods[]`.
//!
//! The file belongs to the player but its content is untrusted input (a profile
//! can be shared or edited): sizes are capped before and after decompression,
//! nothing is executed, and every value that is used later is checked there.
//!
//! An entry of `active_mods[]` is `"<mod name>|<display name>"`. The array is
//! in the game's order, and the game's log lists the same mods in the same order
//! (checked against a real profile in the tests of `companion-service`).

use std::fmt;
use std::fs;
use std::io::Read;
use std::path::Path;

use aes::Aes256;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::NoPadding};
use flate2::read::ZlibDecoder;

/// The game's fixed key for `ScsC` files.
const KEY: [u8; 32] = [
    0x2A, 0x5F, 0xCB, 0x17, 0x91, 0xD2, 0x2F, 0xB6, 0x02, 0x45, 0xB3, 0xD8, 0x36, 0x9E, 0xD0, 0xB2,
    0xC2, 0x73, 0x71, 0x56, 0x3F, 0xBF, 0x1F, 0x3C, 0x9E, 0xDF, 0x6B, 0x11, 0x82, 0x5A, 0x5D, 0x0A,
];
const HEADER: usize = 0x38;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MODS: usize = 1000;
const MAX_ENTRY_BYTES: usize = 512;

/// One entry of `active_mods[]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMod {
    /// The token the game uses: a local mod's file stem, or
    /// `mod_workshop_package.<16 hex digits of the Workshop id>`.
    pub name: String,
    /// The name shown in the game, as the profile remembers it. May be empty.
    pub display: String,
}

impl ProfileMod {
    /// What to call the mod to a person: its display name, or the token if it has none, cut to 80 characters.
    #[must_use]
    pub fn shown(&self) -> String {
        let name = if self.display.is_empty() {
            &self.name
        } else {
            &self.display
        };
        name.chars().take(80).collect()
    }
}

/// What is read from a profile file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileFile {
    /// `profile_name`, if the file has one.
    pub name: Option<String>,
    /// The map module the profile plays on, from `map_path: "/map/<module>.mbd"`.
    pub map_module: Option<String>,
    /// The active mods in the profile's order.
    pub active_mods: Vec<ProfileMod>,
}

/// Why a profile file could not be read.
#[derive(Debug)]
pub enum ProfileFileError {
    Io(std::io::Error),
    TooLarge,
    /// The file is not in a form this reads (binary `BSII`, damaged, unknown).
    Format(&'static str),
}

impl fmt::Display for ProfileFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::TooLarge => f.write_str("the file is too large"),
            Self::Format(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for ProfileFileError {}

/// Read `profile.sii` at `path`.
pub fn read_profile_file(path: &Path) -> Result<ProfileFile, ProfileFileError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(ProfileFileError::Io)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(ProfileFileError::Io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ProfileFileError::TooLarge);
    }
    parse_profile_bytes(&bytes)
}

/// The profile in the bytes of a `profile.sii`, plain or `ScsC`.
pub fn parse_profile_bytes(bytes: &[u8]) -> Result<ProfileFile, ProfileFileError> {
    let text = if bytes.starts_with(b"ScsC") {
        unpack(bytes)?
    } else if bytes.starts_with(b"BSII") {
        return Err(ProfileFileError::Format(
            "the profile is in the binary format",
        ));
    } else {
        bytes.to_vec()
    };
    let text = String::from_utf8_lossy(&text);
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with("SiiNunit") {
        return Err(ProfileFileError::Format(
            "the profile is not a SII text file",
        ));
    }
    Ok(parse_text(text))
}

/// What is inside a `ScsC` container.
fn unpack(bytes: &[u8]) -> Result<Vec<u8>, ProfileFileError> {
    if bytes.len() <= HEADER {
        return Err(ProfileFileError::Format("the file is cut short"));
    }
    let iv = &bytes[0x24..0x34];
    let body = &bytes[HEADER..];
    // A damaged tail is dropped: a whole number of cipher blocks is needed.
    let body = &body[..body.len() - body.len() % 16];
    let mut buffer = body.to_vec();
    cbc::Decryptor::<Aes256>::new_from_slices(&KEY, iv)
        .map_err(|_| ProfileFileError::Format("the file has a bad header"))?
        .decrypt_padded::<NoPadding>(&mut buffer)
        .map_err(|_| ProfileFileError::Format("the file cannot be decrypted"))?;
    let mut text = Vec::new();
    // Zero padding follows the zlib stream; the decoder stops at its end.
    ZlibDecoder::new(buffer.as_slice())
        .take(MAX_TEXT_BYTES + 1)
        .read_to_end(&mut text)
        .map_err(|_| ProfileFileError::Format("the file is damaged"))?;
    if text.len() as u64 > MAX_TEXT_BYTES {
        return Err(ProfileFileError::TooLarge);
    }
    Ok(text)
}

/// Take `profile_name` and `active_mods[]` from the first `user_profile` unit.
fn parse_text(text: &str) -> ProfileFile {
    let mut file = ProfileFile::default();
    let mut indexed: Vec<(usize, ProfileMod)> = Vec::new();
    let mut in_unit = false;
    for line in text.lines() {
        let line = line.trim();
        if !in_unit {
            in_unit = line.starts_with("user_profile");
            continue;
        }
        if line == "}" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "profile_name" {
            file.name = string_value(value);
        } else if key == "map_path" {
            file.map_module = string_value(value)
                .as_deref()
                .and_then(|path| path.strip_prefix("/map/")?.strip_suffix(".mbd"))
                .filter(|m| {
                    !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
                .map(str::to_owned);
        } else if let Some(index) = key
            .strip_prefix("active_mods[")
            .and_then(|rest| rest.strip_suffix(']'))
            && indexed.len() < MAX_MODS
            && let Ok(index) = index.parse::<usize>()
            && let Some(entry) = string_value(value)
        {
            let (name, display) = entry.split_once('|').unwrap_or((entry.as_str(), ""));
            if !name.is_empty() {
                indexed.push((
                    index,
                    ProfileMod {
                        name: name.to_owned(),
                        display: display.to_owned(),
                    },
                ));
            }
        }
    }
    indexed.sort_by_key(|(index, _)| *index);
    file.active_mods = indexed.into_iter().map(|(_, m)| m).collect();
    file
}

/// A SII string, quoted or bare: `\"`, `\\`, `\n`, `\t`, `\r` and `\xNN` bytes (UTF-8).
fn string_value(value: &str) -> Option<String> {
    // The game leaves a value that is one plain word without quotes.
    let Some(inner) = value.strip_prefix('"') else {
        return (!value.is_empty() && value.len() <= MAX_ENTRY_BYTES).then(|| value.to_owned());
    };
    let mut bytes: Vec<u8> = Vec::new();
    let mut chars = inner.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                'n' => bytes.push(b'\n'),
                't' => bytes.push(b'\t'),
                'r' => bytes.push(b'\r'),
                'x' => {
                    let hex: String = chars.by_ref().take(2).collect();
                    bytes.push(u8::from_str_radix(&hex, 16).ok()?);
                }
                other => bytes.extend(other.to_string().as_bytes()),
            },
            c => bytes.extend(c.to_string().as_bytes()),
        }
        if bytes.len() > MAX_ENTRY_BYTES {
            return None;
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "SiiNunit\n{\nuser_profile : _nameless.1 {\n map_path: \"/map/europe.mbd\"\n profile_name: \"Alex\"\n active_mods: 3\n active_mods[1]: \"b|Second \\\"mod\\\"\"\n active_mods[0]: \"a|First | pipe\"\n active_mods[2]: \"mod_workshop_package.000000003A4B7C12|W\\xC3\\xA9\"\n}\nother : x {\n profile_name: \"no\"\n}\n}\n";

    #[test]
    fn the_name_and_the_mods_are_read_in_the_profiles_order() {
        let file = parse_profile_bytes(PLAIN.as_bytes()).unwrap();
        assert_eq!(file.name.as_deref(), Some("Alex"));
        assert_eq!(file.map_module.as_deref(), Some("europe"));
        let names: Vec<_> = file.active_mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "mod_workshop_package.000000003A4B7C12"]);
        assert_eq!(
            file.active_mods[0].display, "First | pipe",
            "split on the first pipe"
        );
        assert_eq!(file.active_mods[1].display, "Second \"mod\"");
        assert_eq!(file.active_mods[2].display, "Wé", "\\x bytes are UTF-8");
    }

    #[test]
    fn a_plain_word_without_quotes_is_a_value_too_and_a_bad_map_path_is_none() {
        let text = "SiiNunit\n{\nuser_profile : _nameless.1 {\n map_path: \"/map/../x.mbd\"\n profile_name: Alex\n}\n}\n";
        let file = parse_profile_bytes(text.as_bytes()).unwrap();
        assert_eq!(file.name.as_deref(), Some("Alex"));
        assert_eq!(file.map_module, None);
    }

    #[test]
    fn a_profile_with_no_mods_has_an_empty_list() {
        let text = "SiiNunit\n{\nuser_profile : _nameless.1 {\n profile_name: \"X\"\n active_mods: 0\n}\n}\n";
        let file = parse_profile_bytes(text.as_bytes()).unwrap();
        assert!(file.active_mods.is_empty());
    }

    /// What the game's `ScsC` container is, made here so the reader is tested
    /// without a real profile (the repository carries none).
    fn container(text: &str, iv: [u8; 16]) -> Vec<u8> {
        use cbc::cipher::BlockModeEncrypt;
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(text.as_bytes()).unwrap();
        let mut body = zlib.finish().unwrap();
        body.resize(body.len().div_ceil(16) * 16, 0);
        let len = body.len();
        cbc::Encryptor::<Aes256>::new_from_slices(&KEY, &iv)
            .unwrap()
            .encrypt_padded::<NoPadding>(&mut body, len)
            .unwrap();
        let mut out = b"ScsC".to_vec();
        out.extend([0; 32]);
        out.extend(iv);
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn an_encrypted_profile_reads_like_a_plain_one() {
        let sealed = container(PLAIN, [7; 16]);
        assert_ne!(&sealed[HEADER..HEADER + 8], &PLAIN.as_bytes()[..8]);
        assert_eq!(
            parse_profile_bytes(&sealed).unwrap(),
            parse_profile_bytes(PLAIN.as_bytes()).unwrap()
        );
    }

    #[test]
    fn damaged_or_unknown_files_are_errors_not_guesses() {
        let sealed = container(PLAIN, [1; 16]);
        for bad in [
            &b""[..],
            b"ScsC",
            &sealed[..HEADER],
            b"BSII\x03\0\0\0",
            b"not a sii file",
        ] {
            assert!(parse_profile_bytes(bad).is_err(), "{bad:?}");
        }
        // Flipped ciphertext decrypts to noise that is not a zlib stream.
        let mut flipped = sealed.clone();
        flipped[HEADER] ^= 0xff;
        assert!(parse_profile_bytes(&flipped).is_err());
    }

    #[test]
    fn an_oversized_text_is_refused() {
        let mut text = String::from(PLAIN);
        text.push_str(&" ".repeat(MAX_TEXT_BYTES as usize));
        assert!(matches!(
            parse_profile_bytes(&container(&text, [2; 16])),
            Err(ProfileFileError::TooLarge)
        ));
    }
}
