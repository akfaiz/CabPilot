//! A minimal PNG writer for the pictures stored in a map package, such as company logos:
//! 8-bit RGBA, no filtering, no interlacing. Android decodes them with its own
//! `BitmapFactory`; nothing here reads PNG.

use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Encodes `rgba` (`width * height * 4` bytes, straight alpha) as a PNG.
/// `None` if the size is zero or does not match the bytes.
#[must_use]
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let row = (width as usize).checked_mul(4)?;
    if width == 0 || height == 0 || row.checked_mul(height as usize)? != rgba.len() {
        return None;
    }
    // Every row starts with its filter type, 0 (none).
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for line in rgba.chunks_exact(row) {
        raw.push(0);
        raw.extend_from_slice(line);
    }
    file(width, height, &raw)
}

/// A PNG file of the filtered rows `raw`.
fn file(width: u32, height: u32, raw: &[u8]) -> Option<Vec<u8>> {
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::best());
    zlib.write_all(raw).ok()?;
    let idat = zlib.finish().ok()?;

    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 8 bits, RGBA, deflate, adaptive filtering, no interlace.
    header.extend([8, 6, 0, 0, 0]);

    let mut out = SIGNATURE.to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    Some(out)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend(crc.sum().to_be_bytes());
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use flate2::read::ZlibDecoder;

    use super::*;

    /// Reads back what [`encode_rgba`] wrote, checking the signature, every
    /// chunk's CRC and the row filters.
    fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        assert_eq!(&png[..8], &SIGNATURE);
        let mut at = 8;
        let (mut width, mut height, mut idat) = (0, 0, Vec::new());
        let mut kinds = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
            let data = &png[at + 8..at + 8 + len];
            let stored = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            let mut crc = Crc::new();
            crc.update(&kind);
            crc.update(data);
            assert_eq!(crc.sum(), stored, "crc of {kind:?}");
            match &kind {
                b"IHDR" => {
                    width = u32::from_be_bytes(data[0..4].try_into().unwrap());
                    height = u32::from_be_bytes(data[4..8].try_into().unwrap());
                    assert_eq!(&data[8..], &[8, 6, 0, 0, 0]);
                }
                b"IDAT" => idat.extend_from_slice(data),
                _ => {}
            }
            kinds.push(kind);
            at += 12 + len;
        }
        assert_eq!(kinds, [*b"IHDR", *b"IDAT", *b"IEND"]);
        let mut raw = Vec::new();
        ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).unwrap();
        let row = width as usize * 4;
        let mut rgba = Vec::new();
        for line in raw.chunks_exact(row + 1) {
            assert_eq!(line[0], 0);
            rgba.extend_from_slice(&line[1..]);
        }
        (width, height, rgba)
    }

    #[test]
    fn an_image_reads_back_the_same() {
        let rgba: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 11) as u8).collect();
        let png = encode_rgba(3, 2, &rgba).unwrap();
        assert_eq!(decode(&png), (3, 2, rgba));
    }

    #[test]
    fn a_size_that_does_not_fit_the_bytes_is_refused() {
        assert!(encode_rgba(0, 1, &[]).is_none());
        assert!(encode_rgba(1, 0, &[]).is_none());
        assert!(encode_rgba(2, 2, &[0; 15]).is_none());
        assert!(encode_rgba(2, 2, &[0; 17]).is_none());
        assert!(encode_rgba(u32::MAX, u32::MAX, &[0; 4]).is_none());
    }
}
