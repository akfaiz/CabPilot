//! Reads the checkpoints of the in-game GPS from a saved game, read-only.
//!
//! The game writes `save/<slot>/game.sii` in a profile's folder, in the same
//! `ScsC` container as `profile.sii`; what is inside is a binary `BSII` file.
//! The SDK does not say where the player put the pins on the in-game map, but the
//! save does: `stored_gps_ahead_waypoints` lists those still ahead, in order.
//! Nothing else is taken from the save, and nothing is ever written to one.
//!
//! The content is untrusted: sizes are capped before and after decompression,
//! every read is checked against the end of the data, and no count from the file
//! drives an allocation.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::profile::Profile;
use crate::profile_sii::{ProfileFileError, unpack};

const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DATA_BYTES: u64 = 256 * 1024 * 1024;
/// How many slots of one profile are looked at.
const MAX_SLOTS: usize = 1000;
/// How many checkpoints are taken from a save.
const MAX_CHECKPOINTS: usize = 100;
/// The `BSII` version this reads.
const VERSION: u32 = 3;
/// Positions are whole numbers of this part of a meter.
const UNITS_PER_M: f64 = 256.0;

const AHEAD: &str = "stored_gps_ahead_waypoints";
const POSITION: &str = "nav_node_position";

/// The newest saved game of the profile with the folder name `id` under the
/// profile folders `roots`, and when it was written. A folder that cannot be
/// read is skipped.
#[must_use]
pub fn newest_save(roots: &[PathBuf], id: &str) -> Option<(PathBuf, SystemTime)> {
    let wanted = Profile::from_id(id)?.id;
    let mut newest: Option<(PathBuf, SystemTime)> = None;
    let profiles = roots
        .iter()
        .filter_map(|root| fs::read_dir(root).ok())
        .flat_map(Iterator::flatten)
        .filter(|entry| {
            let name = entry.file_name();
            (name.to_str().and_then(Profile::from_id)).is_some_and(|p| p.id == wanted)
        });
    for profile in profiles {
        let Ok(slots) = fs::read_dir(profile.path().join("save")) else {
            continue;
        };
        for slot in slots.flatten().take(MAX_SLOTS) {
            let file = slot.path().join("game.sii");
            let Ok(meta) = fs::metadata(&file) else {
                continue;
            };
            if let Ok(at) = meta.modified()
                && meta.is_file()
                && newest.as_ref().is_none_or(|(_, known)| at > *known)
            {
                newest = Some((file, at));
            }
        }
    }
    newest
}

/// The checkpoints still ahead in the saved game at `path`, in order, in game
/// meters (x east, z south). Empty when the player set none.
pub fn read_checkpoints(path: &Path) -> Result<Vec<[f64; 2]>, ProfileFileError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(ProfileFileError::Io)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(ProfileFileError::Io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ProfileFileError::TooLarge);
    }
    if bytes.starts_with(b"ScsC") {
        bytes = unpack(&bytes, MAX_DATA_BYTES)?;
    }
    parse_checkpoints(&bytes).map_err(ProfileFileError::Format)
}

/// The checkpoints ahead in the bytes of a `BSII` file.
fn parse_checkpoints(bytes: &[u8]) -> Result<Vec<[f64; 2]>, &'static str> {
    let mut data = Data(
        bytes
            .strip_prefix(b"BSII")
            .ok_or("the save is not in the binary format")?,
    );
    if data.u32()? != VERSION {
        return Err("the save is of a version this does not read");
    }
    let mut kinds: HashMap<u32, Vec<Field>> = HashMap::new();
    let mut ahead: Vec<Id> = Vec::new();
    let mut positions: HashMap<Id, [i32; 3]> = HashMap::new();
    loop {
        let kind = data.u32()?;
        if kind != 0 {
            let fields = kinds.get(&kind).ok_or("the save has a unit of no kind")?;
            let unit = data.id()?;
            for field in fields {
                match field.what {
                    What::Ahead => {
                        for _ in 0..data.u32()? {
                            let id = data.id()?;
                            if ahead.len() < MAX_CHECKPOINTS {
                                ahead.push(id);
                            }
                        }
                    }
                    What::Position => {
                        let at = [data.i32()?, data.i32()?, data.i32()?];
                        positions.insert(unit.clone(), at);
                    }
                    What::Other => data.skip_value(field.code)?,
                }
            }
            continue;
        }
        // The description of a kind of unit; one that is not valid ends the file.
        if data.u8()? == 0 {
            break;
        }
        let id = data.u32()?;
        data.string()?;
        let mut fields = Vec::new();
        loop {
            let code = data.u32()?;
            if code == 0 {
                break;
            }
            let name = data.string()?;
            if code == ORDINAL {
                // The words its numbers stand for.
                for _ in 0..data.u32()? {
                    data.u32()?;
                    data.string()?;
                }
            }
            let what = match code {
                ID_LIST if name == AHEAD.as_bytes() => What::Ahead,
                INT3 if name == POSITION.as_bytes() => What::Position,
                _ => What::Other,
            };
            fields.push(Field { code, what });
        }
        kinds.insert(id, fields);
    }
    Ok(ahead
        .iter()
        .filter_map(|id| positions.get(id))
        .map(|&[x, _, z]| [f64::from(x) / UNITS_PER_M, f64::from(z) / UNITS_PER_M])
        .collect())
}

struct Field {
    code: u32,
    what: What,
}

enum What {
    Ahead,
    Position,
    Other,
}

/// The name of a unit: a number, or words packed in numbers.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Id {
    Nameless(u64),
    Named(Vec<u64>),
}

const INT3: u32 = 0x11;
const ORDINAL: u32 = 0x37;
const ID_LIST: u32 = 0x3A;

/// What is left of the file. Every read fails at its end.
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], &'static str> {
        let (taken, rest) = (self.0.split_at_checked(count)).ok_or("the save is cut short")?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        let taken = self.take(N)?;
        taken.try_into().map_err(|_| "the save is cut short")
    }

    fn u8(&mut self) -> Result<u8, &'static str> {
        Ok(self.array::<1>()?[0])
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i32(&mut self) -> Result<i32, &'static str> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, &'static str> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn string(&mut self) -> Result<&'a [u8], &'static str> {
        let length = self.u32()?;
        self.take(length as usize)
    }

    fn id(&mut self) -> Result<Id, &'static str> {
        match self.u8()? {
            u8::MAX => Ok(Id::Nameless(self.u64()?)),
            parts => (0..parts)
                .map(|_| self.u64())
                .collect::<Result<_, _>>()
                .map(Id::Named),
        }
    }

    fn skip_id(&mut self) -> Result<(), &'static str> {
        let parts = match self.u8()? {
            u8::MAX => 1,
            parts => usize::from(parts),
        };
        self.take(parts * 8).map(|_| ())
    }

    /// Skips a value of the type `code`. The code of a list is that of what it holds and one.
    fn skip_value(&mut self, code: u32) -> Result<(), &'static str> {
        let list = code.is_multiple_of(2);
        let count = if list { self.u32()? } else { 1 };
        let size = match if list { code - 1 } else { code } {
            0x01 => {
                for _ in 0..count {
                    self.string()?;
                }
                return Ok(());
            }
            0x39 | 0x3B | 0x3D => {
                for _ in 0..count {
                    self.skip_id()?;
                }
                return Ok(());
            }
            0x35 => 1,
            0x29 | 0x2B => 2,
            0x05 | 0x25 | 0x27 | 0x2F | ORDINAL => 4,
            0x03 | 0x07 | 0x31 | 0x33 | 0x41 => 8,
            0x09 | INT3 => 12,
            0x17 => 16,
            0x19 => 32,
            _ => return Err("the save has a type of value this does not know"),
        };
        let bytes = (count as usize).checked_mul(size);
        self.take(bytes.ok_or("the save is cut short")?).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up save, written as the game writes one.
    #[derive(Default)]
    struct Made(Vec<u8>);

    impl Made {
        fn new() -> Self {
            Self(b"BSII\x03\0\0\0".to_vec())
        }

        fn number(mut self, value: u32) -> Self {
            self.0.extend(value.to_le_bytes());
            self
        }

        fn text(self, text: &str) -> Self {
            let mut made = self.number(text.len() as u32);
            made.0.extend(text.as_bytes());
            made
        }

        fn id(mut self, id: u64) -> Self {
            self.0.push(u8::MAX);
            self.0.extend(id.to_le_bytes());
            self
        }

        fn kind(mut self, id: u32, name: &str, fields: &[(u32, &str)]) -> Self {
            self = self.number(0);
            self.0.push(1);
            self = self.number(id).text(name);
            for (code, name) in fields {
                self = self.number(*code).text(name);
                if *code == ORDINAL {
                    self = self.number(1).number(7).text("seven");
                }
            }
            self.number(0)
        }

        fn point(self, id: u64, [x, z]: [i32; 2]) -> Self {
            self.number(2)
                .id(id)
                .number(x as u32)
                .number(5)
                .number(z as u32)
        }

        fn end(self) -> Vec<u8> {
            let mut made = self.number(0);
            made.0.push(0);
            made.0
        }
    }

    fn save(ahead: &[u64]) -> Vec<u8> {
        let mut made = Made::new()
            .kind(
                1,
                "economy",
                &[
                    (0x02, "names"),
                    (ORDINAL, "word"),
                    (0x06, "numbers"),
                    (ID_LIST, "stored_gps_behind_waypoints"),
                    (ID_LIST, AHEAD),
                    (0x35, "flag"),
                ],
            )
            .kind(2, "gps_waypoint_storage", &[(INT3, POSITION)])
            .number(1)
            .id(1)
            .number(2)
            .text("one")
            .text("")
            .number(7)
            .number(3)
            .number(0)
            .number(0)
            .number(0)
            .number(1)
            .id(9)
            .number(ahead.len() as u32);
        for &id in ahead {
            made = made.id(id);
        }
        made.0.push(1);
        made.point(9, [1, 1])
            .point(10, [-256, 512])
            .point(11, [128, -64])
            .end()
    }

    #[test]
    fn the_checkpoints_ahead_are_read_in_order_and_in_meters() {
        assert_eq!(
            parse_checkpoints(&save(&[11, 10])).unwrap(),
            [[0.5, -0.25], [-1.0, 2.0]]
        );
        assert!(parse_checkpoints(&save(&[])).unwrap().is_empty());
        // One that is not described is left out.
        assert_eq!(parse_checkpoints(&save(&[99, 10])).unwrap().len(), 1);
    }

    #[test]
    fn a_damaged_save_is_an_error_wherever_it_ends() {
        let whole = save(&[10]);
        for length in 0..whole.len() {
            assert!(parse_checkpoints(&whole[..length]).is_err(), "{length}");
        }
        assert!(parse_checkpoints(b"SiiNunit\n{\n}\n").is_err());
        assert!(parse_checkpoints(b"BSII\x02\0\0\0").is_err());
        // Counts and lengths far past the end.
        let huge = Made::new().number(0);
        for code in [0x02, 0x1A, ID_LIST] {
            let many = Made::new()
                .kind(1, "a", &[(code, "b")])
                .number(1)
                .id(1)
                .number(u32::MAX);
            assert!(parse_checkpoints(&many.0).is_err());
        }
        assert!(parse_checkpoints(&huge.0).is_err());
        let unknown = Made::new().kind(1, "a", &[(0x7F, "b")]).number(1).id(1);
        assert!(parse_checkpoints(&unknown.end()).is_err());
    }

    #[test]
    fn the_newest_save_of_the_profile_is_found_among_the_folders() {
        let dir = std::env::temp_dir().join(format!("cabpilot-saves-{}", std::process::id()));
        let write = |root: &str, profile: &str, slot: &str, age_s: u64| {
            let slot = dir.join(root).join(profile).join("save").join(slot);
            fs::create_dir_all(&slot).unwrap();
            let file = fs::File::create(slot.join("game.sii")).unwrap();
            let at = SystemTime::now() - std::time::Duration::from_secs(age_s);
            file.set_modified(at).unwrap();
        };
        write("a", "416C6578", "autosave", 50);
        write("b", "416C6578", "quicksave", 20);
        write("b", "416C6578", "1", 90);
        write("b", "426F", "autosave", 1);
        let roots = [dir.join("a"), dir.join("b"), dir.join("missing")];
        let (found, _) = newest_save(&roots, "416c6578").unwrap();
        assert!(found.ends_with("416C6578/save/quicksave/game.sii"));
        assert_eq!(newest_save(&roots, "43"), None);
        assert_eq!(newest_save(&roots, "../b"), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
