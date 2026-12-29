//! A minimal PNG writer for the images stored in a map package: company logos (8-bit
//! RGBA, no filtering) and height tiles (8-bit RGB, filtered), no interlacing. Android
//! decodes them with its own `BitmapFactory`; nothing here reads PNG.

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
    // Color type 6 is RGBA.
    file(width, height, 6, &raw, Compression::best())
}

/// Encodes `rgb` (`width * height * 3` bytes) as a PNG. Each row has the filter that
/// leaves the least of it, which halves the size of a surface. `None` as for
/// [`encode_rgba`].
pub(crate) fn encode_rgb(width: u32, height: u32, rgb: &[u8]) -> Option<Vec<u8>> {
    const PIXEL: usize = 3;
    let row = (width as usize).checked_mul(PIXEL)?;
    if width == 0 || height == 0 || row.checked_mul(height as usize)? != rgb.len() {
        return None;
    }
    let mut raw = Vec::with_capacity(rgb.len() + height as usize);
    let mut above = vec![0_u8; row];
    let mut best = Vec::with_capacity(row);
    let mut tried = Vec::with_capacity(row);
    for line in rgb.chunks_exact(row) {
        let (mut least, mut kind) = (u64::MAX, 0);
        // Sub, up and Paeth.
        for filter in [1_u8, 2, 4] {
            tried.clear();
            tried.extend(line.iter().enumerate().map(|(k, v)| {
                let (left, corner) = match k.checked_sub(PIXEL) {
                    Some(k) => (line[k], above[k]),
                    None => (0, 0),
                };
                v.wrapping_sub(match filter {
                    1 => left,
                    2 => above[k],
                    _ => paeth(left, above[k], corner),
                })
            }));
            let left: u64 = tried
                .iter()
                .map(|v| u64::from((*v).min(v.wrapping_neg())))
                .sum();
            if left < least {
                (least, kind) = (left, filter);
                std::mem::swap(&mut best, &mut tried);
            }
        }
        raw.push(kind);
        raw.extend_from_slice(&best);
        above.copy_from_slice(line);
    }
    // Color type 2 is RGB.
    file(width, height, 2, &raw, Compression::default())
}

/// The Paeth predictor of the PNG specification.
fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, up, corner].map(i16::from);
    let guess = a + b - c;
    let [da, db, dc] = [a, b, c].map(|v| (guess - v).abs());
    if da <= db && da <= dc {
        left
    } else if db <= dc {
        up
    } else {
        corner
    }
}

/// A PNG file of the filtered rows `raw`.
fn file(width: u32, height: u32, color: u8, raw: &[u8], level: Compression) -> Option<Vec<u8>> {
    let mut zlib = ZlibEncoder::new(Vec::new(), level);
    zlib.write_all(raw).ok()?;
    let idat = zlib.finish().ok()?;

    let mut header = Vec::with_capacity(13);
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 8 bits, the color type, deflate, adaptive filtering, no interlace.
    header.extend([8, color, 0, 0, 0]);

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
pub(crate) mod tests {
    use std::io::Read;

    use flate2::read::ZlibDecoder;

    use super::*;

    /// The width and the pixels of what [`encode_rgb`] wrote.
    pub(crate) fn decode_rgb(png: &[u8]) -> (usize, Vec<u8>) {
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[24..29], &[8, 2, 0, 0, 0]);
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap()) as usize;
        let length = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        let mut raw = Vec::new();
        ZlibDecoder::new(&png[41..41 + length])
            .read_to_end(&mut raw)
            .unwrap();
        let row = width * 3;
        let mut out: Vec<u8> = Vec::new();
        for line in raw.chunks_exact(row + 1) {
            let start = out.len();
            for (k, v) in line[1..].iter().enumerate() {
                let left = if k < 3 { 0 } else { out[start + k - 3] };
                let up = if start == 0 { 0 } else { out[start - row + k] };
                let corner = if k < 3 || start == 0 {
                    0
                } else {
                    out[start - row + k - 3]
                };
                out.push(v.wrapping_add(match line[0] {
                    1 => left,
                    2 => up,
                    4 => paeth(left, up, corner),
                    other => panic!("filter {other}"),
                }));
            }
        }
        (width, out)
    }

    #[test]
    fn a_filtered_picture_is_read_back() {
        let rgb: Vec<u8> = (0..40 * 30 * 3_u32)
            .map(|k| (k * k / 700 + k % 3 * 90) as u8)
            .collect();
        let png = encode_rgb(40, 30, &rgb).unwrap();
        assert_eq!(decode_rgb(&png), (40, rgb.clone()));
        assert!(encode_rgb(40, 31, &rgb).is_none());
        assert!(encode_rgb(0, 30, &[]).is_none());
    }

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
