//! The file of a whole map, `map/<module>.mbd`. Its sectors hold all that is on the map; of this
//! file only the scale is read.

use crate::error::MapError;
use crate::reader::Reader;
use crate::sector::SUPPORTED_VERSION;

/// The oldest version the place of the scale was checked in.
const OLDEST_CHECKED_VERSION: i32 = 858;
/// What the scale, a 32-bit float, comes after. That of cities follows it.
const MARK: i32 = 0xb2c0_c0de_u32.cast_signed();
/// Where that mark can be: what lies before it is shorter in some files of old editors.
const MARKS_AT: [usize; 2] = [48, 56];

/// How many meters of the real world a game meter of the map stands for: 19 in Europe, 1 on a map
/// that is not of the real world.
///
/// # Errors
/// If the file is cut short, of a version not known to be laid out so or without the mark, or the
/// number there is no scale.
pub fn parse_map_scale(data: &[u8]) -> Result<f64, MapError> {
    let reader = Reader::new(data);
    let version = reader.i32(0)?;
    if !(OLDEST_CHECKED_VERSION..=SUPPORTED_VERSION).contains(&version) {
        return Err(MapError::UnsupportedVersion(version));
    }
    let mut mark = None;
    for at in MARKS_AT {
        if reader.i32(at)? == MARK {
            mark = Some(at);
            break;
        }
    }
    let mark = mark.ok_or_else(|| MapError::Corrupt("the map has no mark of its scale".into()))?;
    let scale = f64::from(reader.f32(mark + 4)?);
    if !(1.0..=1000.0).contains(&scale) {
        return Err(MapError::Corrupt(format!("the map has a scale of {scale}")));
    }
    Ok(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(version: i32, scale: f32) -> Vec<u8> {
        file_with_mark_at(56, version, scale)
    }

    fn file_with_mark_at(at: usize, version: i32, scale: f32) -> Vec<u8> {
        let mut file = vec![0; at + 13];
        file[..4].copy_from_slice(&version.to_le_bytes());
        file[at..at + 4].copy_from_slice(&[0xde, 0xc0, 0xc0, 0xb2]);
        file[at + 4..at + 8].copy_from_slice(&scale.to_le_bytes());
        file[at + 8..at + 12].copy_from_slice(&3.0_f32.to_le_bytes());
        file
    }

    #[test]
    fn the_scale_of_a_map_is_read() {
        assert_eq!(parse_map_scale(&file(907, 19.0)), Ok(19.0));
        assert_eq!(parse_map_scale(&file(858, 1.0)), Ok(1.0));
        // The shorter file of an old editor.
        let short = file_with_mark_at(48, 858, 19.0);
        assert_eq!((short.len(), parse_map_scale(&short)), (61, Ok(19.0)));
    }

    #[test]
    fn a_file_that_gives_no_scale_is_refused() {
        for scale in [0.0, -19.0, 1.0e9, f32::NAN, f32::INFINITY] {
            let found = parse_map_scale(&file(907, scale));
            assert!(matches!(found, Err(MapError::Corrupt(_))), "{scale}");
        }
        for version in [857, 908] {
            assert_eq!(
                parse_map_scale(&file(version, 19.0)),
                Err(MapError::UnsupportedVersion(version))
            );
        }
        let mut unmarked = file(907, 19.0);
        unmarked[56] = 0;
        assert!(matches!(
            parse_map_scale(&unmarked),
            Err(MapError::Corrupt(_))
        ));
        let whole = file(907, 19.0);
        for cut in 0..64 {
            assert!(parse_map_scale(&whole[..cut]).is_err(), "cut at {cut}");
        }
    }
}
