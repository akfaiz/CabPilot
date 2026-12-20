//! Textures of a HashFS version 2 archive.
//!
//! A texture entry (a `.tobj` path) has no plain data. Its metadata words say
//! what it is (checked on the 264 company logos of the base game, all
//! alike):
//!
//! ```text
//! type 0x01  image:  u32 (width - 1) | (height - 1) << 16
//!                    u32 mip count - 1 in bits 0..4, DXGI format in bits 4..12
//! type 0x02  sample (filtering; not read)
//! type 0x84  the pixel data, a 16 byte descriptor as for plain entries
//!            (compression 3: GDeflate)
//! ```
//!
//! The data is a DirectStorage GDeflate stream: `u8 4`, `u8 0xfb`, `u16` tile
//! count, `u32` (tile size index in bits 0..2, size of the last tile in bits
//! 2..20), then one `u32` per tile and the tiles. Only one tile (up to 64 KiB
//! of pixels) is read, which is all a small interface image needs.

use gdeflate_sys as sys;

use crate::error::ArchiveError;

/// DXGI format numbers read here: 8-bit four-channel pixels.
const FORMAT_RGBA: u8 = 28;
const FORMAT_RGBA_SRGB: u8 = 29;
const FORMAT_BGRA: u8 = 87;
const FORMAT_BGRA_SRGB: u8 = 91;
/// Four bytes per pixel, blue first, the fourth byte not alpha (`B8G8R8X8`).
/// The game's map icons are made this way: each byte is one distance field of a
/// signed-distance-field icon, so all four bytes are kept as they are.
const FORMAT_BGRX: u8 = 88;
const FORMAT_BGRX_SRGB: u8 = 93;

/// Rows of pixels in a texture entry start at multiples of this many bytes.
const ROW_ALIGN: usize = 256;

/// The most pixel bytes one tile holds.
const TILE_BYTES: usize = 64 * 1024;

/// An image read from an archive: `width * height` pixels of 8-bit RGBA, the
/// colors as stored (sRGB for the game's interface images). For the `B8G8R8X8`
/// formats the fourth byte is whatever the file holds, not alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What a texture entry says of its image and its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureHeader {
    pub width: u32,
    pub height: u32,
    /// Mip levels, the largest first.
    pub mips: u32,
    /// The DXGI format number.
    pub format: u8,
    /// Bytes of data in the archive, and when unpacked.
    pub stored: u64,
    pub size: u64,
}

/// What the image words of a texture entry say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub format: u8,
}

impl ImageInfo {
    pub(crate) fn from_words(w0: u32, w1: u32) -> Self {
        Self {
            width: (w0 & 0xffff) + 1,
            height: (w0 >> 16) + 1,
            mips: (w1 & 0xf) + 1,
            format: ((w1 >> 4) & 0xff) as u8,
        }
    }

    /// Turns the decoded pixel bytes into a [`Texture`].
    pub(crate) fn texture(self, path: &str, bytes: &[u8]) -> Result<Texture, ArchiveError> {
        if self.mips != 1 {
            return Err(ArchiveError::Unsupported(format!(
                "\"{path}\" has {} mip levels; only single-level textures are read",
                self.mips
            )));
        }
        let swap = match self.format {
            FORMAT_RGBA | FORMAT_RGBA_SRGB => false,
            FORMAT_BGRA | FORMAT_BGRA_SRGB | FORMAT_BGRX | FORMAT_BGRX_SRGB => true,
            other => {
                return Err(ArchiveError::Unsupported(format!(
                    "\"{path}\" has pixel format {other}; only 8-bit RGBA, BGRA and BGRX are read"
                )));
            }
        };
        // Every row starts at a multiple of 256 bytes; the last one is not padded.
        // A 128-pixel-wide image has no padding at all, a 32-pixel one has half.
        let row = self.width as usize * 4;
        let pitch = row.next_multiple_of(ROW_ALIGN);
        let need = pitch * (self.height as usize - 1) + row;
        if bytes.len() < need {
            return Err(ArchiveError::Corrupt(format!(
                "\"{path}\" holds {} bytes of pixels, a {}x{} image needs {need}",
                bytes.len(),
                self.width,
                self.height
            )));
        }
        let mut rgba = Vec::with_capacity(row * self.height as usize);
        for y in 0..self.height as usize {
            rgba.extend_from_slice(&bytes[y * pitch..y * pitch + row]);
        }
        if swap {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Ok(Texture {
            width: self.width,
            height: self.height,
            rgba,
        })
    }
}

/// Decodes a one-tile DirectStorage GDeflate stream that must produce exactly
/// `expected` bytes. The stream comes from an archive and is untrusted: every
/// length is checked first, and the decoder is told how much room it has.
pub(crate) fn gdeflate_inflate(stored: &[u8], expected: usize) -> Result<Vec<u8>, ArchiveError> {
    let bad = |why: &str| ArchiveError::Corrupt(format!("GDeflate stream {why}"));
    if stored.len() < 12 {
        return Err(bad("is cut short"));
    }
    let (id, magic) = (stored[0], stored[1]);
    let tiles = u16::from_le_bytes([stored[2], stored[3]]);
    let flags = u32::from_le_bytes(stored[4..8].try_into().expect("4 bytes"));
    if id != 4 || magic != !id {
        return Err(bad("has no GDeflate header"));
    }
    if tiles != 1 {
        return Err(ArchiveError::Unsupported(format!(
            "a GDeflate stream of {tiles} tiles (one is read)"
        )));
    }
    let last = ((flags >> 2) & 0x3_ffff) as usize;
    if expected == 0
        || expected > TILE_BYTES
        || (last != expected && !(last == 0 && expected == TILE_BYTES))
    {
        return Err(bad("does not match the size the archive declares"));
    }
    let tile = u32::from_le_bytes(stored[8..12].try_into().expect("4 bytes")) as usize;
    let Some(payload) = stored.get(12..).and_then(|rest| rest.get(..tile)) else {
        return Err(bad("has a tile that runs past its end"));
    };
    let mut out = vec![0_u8; expected];
    let mut written = 0_usize;
    // SAFETY: the decompressor is allocated here and freed below; the input
    // page points at `payload`, which outlives the call, with its true length;
    // the output buffer is `expected` bytes long and the library is given that
    // length as its limit. libdeflate is built to take untrusted input.
    let result = unsafe {
        let decompressor = sys::libdeflate_alloc_gdeflate_decompressor();
        if decompressor.is_null() {
            return Err(bad("cannot be decoded: out of memory"));
        }
        let mut page = sys::libdeflate_gdeflate_in_page {
            data: payload.as_ptr().cast(),
            nbytes: payload.len(),
        };
        let result = sys::libdeflate_gdeflate_decompress(
            decompressor,
            &mut page,
            1,
            out.as_mut_ptr().cast(),
            expected,
            &mut written,
        );
        sys::libdeflate_free_gdeflate_decompressor(decompressor);
        result
    };
    if result != sys::libdeflate_result_LIBDEFLATE_SUCCESS || written != expected {
        return Err(bad("does not decode to the size the archive declares"));
    }
    Ok(out)
}

/// Decodes a DirectStorage GDeflate stream of any number of 64 KiB tiles that
/// must produce exactly `expected` bytes (at most `limit`). After the header
/// comes one `u32` per tile: the first is the stored size of the *last* tile,
/// the others the offset of their tile in the data that follows (the first
/// tile is at offset 0). The stream is untrusted, as for [`gdeflate_inflate`].
pub(crate) fn gdeflate_inflate_tiles(
    stored: &[u8],
    expected: usize,
    limit: usize,
) -> Result<Vec<u8>, ArchiveError> {
    let bad = |why: &str| ArchiveError::Corrupt(format!("GDeflate stream {why}"));
    if stored.len() < 12 || stored[0] != 4 || stored[1] != !4 {
        return Err(bad("has no GDeflate header"));
    }
    let tiles = usize::from(u16::from_le_bytes([stored[2], stored[3]]));
    let flags = u32::from_le_bytes(stored[4..8].try_into().expect("4 bytes"));
    let last = ((flags >> 2) & 0x3_ffff) as usize;
    let last = if last == 0 { TILE_BYTES } else { last };
    if tiles == 0 || flags & 3 != 1 || last > TILE_BYTES {
        return Err(bad("has tiles of a size that is not read"));
    }
    let total = (tiles - 1) * TILE_BYTES + last;
    if total != expected || expected > limit {
        return Err(bad("does not match the size the archive declares"));
    }
    let table_end = 8 + 4 * tiles;
    let Some(table) = stored.get(8..table_end) else {
        return Err(bad("is cut short"));
    };
    let word = |i: usize| u32::from_le_bytes(table[4 * i..4 * i + 4].try_into().expect("4 bytes"));
    let data = &stored[table_end..];
    let mut out = vec![0_u8; expected];
    // SAFETY: see `gdeflate_inflate`; each tile is given its own slice of the
    // input and of the output, with their true lengths.
    let decompressor = unsafe { sys::libdeflate_alloc_gdeflate_decompressor() };
    if decompressor.is_null() {
        return Err(bad("cannot be decoded: out of memory"));
    }
    let mut failure = None;
    for i in 0..tiles {
        let begin = if i == 0 { 0 } else { word(i) as usize };
        // The last tile ends where the data does, and is as long as the table says.
        let end = if i + 1 < tiles {
            word(i + 1) as usize
        } else {
            begin.saturating_add(word(0) as usize)
        };
        if i + 1 == tiles && end != data.len() {
            failure = Some("has a last tile that is not as long as it says");
            break;
        }
        let want = if i + 1 == tiles { last } else { TILE_BYTES };
        let Some(payload) = data
            .get(begin..end)
            .filter(|p| begin < end && !p.is_empty())
        else {
            failure = Some("has a tile that runs past its end");
            break;
        };
        let target = &mut out[i * TILE_BYTES..i * TILE_BYTES + want];
        let mut written = 0_usize;
        let result = unsafe {
            let mut page = sys::libdeflate_gdeflate_in_page {
                data: payload.as_ptr().cast(),
                nbytes: payload.len(),
            };
            sys::libdeflate_gdeflate_decompress(
                decompressor,
                &mut page,
                1,
                target.as_mut_ptr().cast(),
                want,
                &mut written,
            )
        };
        if result != sys::libdeflate_result_LIBDEFLATE_SUCCESS || written != want {
            failure = Some("does not decode to the size the archive declares");
            break;
        }
    }
    unsafe { sys::libdeflate_free_gdeflate_decompressor(decompressor) };
    match failure {
        Some(why) => Err(bad(why)),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-tile DirectStorage stream around data compressed by the same codec.
    fn stream(pixels: &[u8]) -> Vec<u8> {
        let mut compressor = gdeflate::Compressor::new(gdeflate::CompressionLevel::Level6).unwrap();
        let packed = compressor.compress(pixels, TILE_BYTES).unwrap();
        assert_eq!(packed.tiles.len(), 1);
        let mut out = vec![4, 0xfb, 1, 0];
        // Tile size index 1 (64 KiB) and the size of the last tile.
        out.extend((1_u32 | ((pixels.len() as u32) << 2)).to_le_bytes());
        out.extend((packed.bytes.len() as u32).to_le_bytes());
        out.extend(&packed.bytes);
        out
    }

    /// A stream of as many tiles as `data` takes, laid out as the game's archives
    /// do: the first table entry is the size of the last tile, the others offsets.
    fn tiles_stream(data: &[u8]) -> Vec<u8> {
        let mut compressor = gdeflate::Compressor::new(gdeflate::CompressionLevel::Level6).unwrap();
        let packed = compressor.compress(data, TILE_BYTES).unwrap();
        let n = packed.tiles.len();
        let last = data.len() - (n - 1) * TILE_BYTES;
        let mut out = vec![4, 0xfb];
        out.extend((n as u16).to_le_bytes());
        let flags = 1_u32
            | if last == TILE_BYTES {
                0
            } else {
                (last as u32) << 2
            };
        out.extend(flags.to_le_bytes());
        out.extend(packed.tiles[n - 1].compressed_size.to_le_bytes());
        let mut offset = 0_u32;
        for tile in &packed.tiles[..n - 1] {
            offset += tile.compressed_size;
            out.extend(offset.to_le_bytes());
        }
        out.extend(&packed.bytes);
        out
    }

    fn big() -> Vec<u8> {
        (0..3 * TILE_BYTES + 1234)
            .map(|i| ((i / 3) ^ (i >> 9)) as u8)
            .collect()
    }

    #[test]
    fn a_stream_of_many_tiles_inflates_to_what_went_in() {
        let data = big();
        let stream = tiles_stream(&data);
        assert_eq!(
            gdeflate_inflate_tiles(&stream, data.len(), 1 << 20).unwrap(),
            data
        );
        // A whole number of tiles has no "last tile size" in the header.
        let whole = &data[..2 * TILE_BYTES];
        assert_eq!(
            gdeflate_inflate_tiles(&tiles_stream(whole), whole.len(), 1 << 20).unwrap(),
            whole
        );
    }

    #[test]
    fn a_bad_stream_of_many_tiles_is_an_error_never_a_guess() {
        let data = big();
        let good = tiles_stream(&data);
        let n = data.len();
        for cut in (0..good.len()).step_by(97) {
            assert!(
                gdeflate_inflate_tiles(&good[..cut], n, 1 << 20).is_err(),
                "cut at {cut}"
            );
        }
        // The wrong size, or a size over the limit.
        assert!(gdeflate_inflate_tiles(&good, n + 1, 1 << 20).is_err());
        assert!(gdeflate_inflate_tiles(&good, n, n - 1).is_err());
        // Offsets that run backwards or past the end.
        let mut backwards = good.clone();
        backwards[12..16].copy_from_slice(&1_u32.to_le_bytes());
        assert!(gdeflate_inflate_tiles(&backwards, n, 1 << 20).is_err());
        let mut beyond = good.clone();
        beyond[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(gdeflate_inflate_tiles(&beyond, n, 1 << 20).is_err());
        // No tiles at all, and a header that is not one.
        let mut none = good.clone();
        none[2] = 0;
        none[3] = 0;
        assert!(gdeflate_inflate_tiles(&none, n, 1 << 20).is_err());
        let mut header = good.clone();
        header[0] ^= 1;
        assert!(gdeflate_inflate_tiles(&header, n, 1 << 20).is_err());
    }

    fn pixels() -> Vec<u8> {
        (0..4 * 8 * 4).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn a_compressed_tile_inflates_to_what_went_in() {
        let data = pixels();
        assert_eq!(gdeflate_inflate(&stream(&data), data.len()).unwrap(), data);
    }

    #[test]
    fn a_bad_stream_is_an_error_never_a_guess() {
        let data = pixels();
        let good = stream(&data);
        let n = data.len();
        // Cut short, at every length.
        for cut in 0..good.len() {
            assert!(gdeflate_inflate(&good[..cut], n).is_err(), "cut at {cut}");
        }
        // Wrong header bytes.
        for at in [0, 1] {
            let mut bad = good.clone();
            bad[at] ^= 0x55;
            assert!(gdeflate_inflate(&bad, n).is_err());
        }
        // A size the header does not declare, or one that cannot be a tile.
        assert!(gdeflate_inflate(&good, n + 4).is_err());
        assert!(gdeflate_inflate(&good, 0).is_err());
        // More than one tile is not read.
        let mut many = good.clone();
        many[2] = 2;
        assert!(matches!(
            gdeflate_inflate(&many, n),
            Err(ArchiveError::Unsupported(_))
        ));
        // A tile that claims more bytes than there are.
        let mut long = good.clone();
        long[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(gdeflate_inflate(&long, n).is_err());
        // Damaged payload bytes decode to an error or to other bytes, never a panic.
        for at in 12..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0xff;
            if let Ok(out) = gdeflate_inflate(&bad, n) {
                assert_eq!(out.len(), n);
            }
        }
    }

    #[test]
    fn image_words_read_the_size_mips_and_format() {
        // The words of a real logo entry: 128 x 32, one level, format 91.
        let info = ImageInfo::from_words(0x001f_007f, 0x0980_05b0);
        assert_eq!(
            info,
            ImageInfo {
                width: 128,
                height: 32,
                mips: 1,
                format: 91
            }
        );
    }

    #[test]
    fn bgra_becomes_rgba_and_other_shapes_are_refused() {
        let info = ImageInfo {
            width: 2,
            height: 1,
            mips: 1,
            format: FORMAT_BGRA_SRGB,
        };
        let t = info.texture("x", &[1, 2, 3, 4, 5, 6, 7, 8, 99]).unwrap();
        assert_eq!((t.width, t.height), (2, 1));
        assert_eq!(t.rgba, [3, 2, 1, 4, 7, 6, 5, 8]);
        let rgba = ImageInfo {
            format: FORMAT_RGBA,
            ..info
        };
        assert_eq!(
            rgba.texture("x", &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap().rgba,
            [1, 2, 3, 4, 5, 6, 7, 8]
        );
        // A 32-pixel row is 128 bytes, stored every 256: the second row starts
        // after 128 bytes of padding, and the last row has none.
        let narrow = ImageInfo {
            width: 32,
            height: 2,
            ..info
        };
        let mut stored = vec![0_u8; 256 + 128];
        stored[..4].copy_from_slice(&[1, 2, 3, 4]);
        stored[256..260].copy_from_slice(&[5, 6, 7, 8]);
        let t = narrow.texture("x", &stored).unwrap();
        assert_eq!(t.rgba.len(), 32 * 2 * 4);
        assert_eq!(&t.rgba[..4], &[3, 2, 1, 4]);
        assert_eq!(&t.rgba[128..132], &[7, 6, 5, 8]);
        assert!(narrow.texture("x", &stored[..383]).is_err());
        // The X formats keep all four bytes, blue and red swapped.
        let bgrx = ImageInfo {
            format: FORMAT_BGRX,
            ..info
        };
        assert_eq!(
            bgrx.texture("x", &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap().rgba,
            [3, 2, 1, 4, 7, 6, 5, 8]
        );
        // Too few bytes, several mip levels, a compressed block format.
        assert!(info.texture("x", &[0; 7]).is_err());
        assert!(ImageInfo { mips: 2, ..info }.texture("x", &[0; 8]).is_err());
        assert!(
            ImageInfo { format: 77, ..info }
                .texture("x", &[0; 8])
                .is_err()
        );
    }
}
