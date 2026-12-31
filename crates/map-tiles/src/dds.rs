//! Small pictures in DDS files, the way mods keep their logos and road shields.

/// The most pixels of a picture that is read: far more than an icon needs.
const MAX_PIXELS: usize = 1024 * 1024;

/// How the pixels of a file are kept.
#[derive(Clone, Copy)]
enum Pixels {
    Bc1,
    Bc2,
    Bc3,
    Bc7,
    /// Four bytes a pixel, and where red, green, blue and alpha are in them.
    /// `None` is a picture without alpha.
    Plain([usize; 3], Option<usize>),
}

/// Unpacks a block into 4 by 4 pixels, with this many bytes to a row.
type DecodeBlock = fn(&[u8], &mut [u8], usize);

/// The largest level of the picture in the DDS `file`: its width, its height and
/// its pixels as RGBA. Read are BC1, BC2, BC3 and BC7 blocks and plain pixels of
/// four bytes.
///
/// # Errors
/// If the file is no such picture, is cut short or has more than a million pixels.
pub fn decode_dds(file: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let word = |at: usize| {
        file.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or("the picture is cut short")
    };
    if file.get(..4) != Some(b"DDS ") {
        return Err("the picture is not a DDS file".to_owned());
    }
    let (height, width) = (word(12)?, word(16)?);
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > MAX_PIXELS) {
        return Err(format!("the picture is {width} x {height} pixels"));
    }
    let unread = || "the picture has a pixel format that is not read".to_owned();
    let (data, pixels) = match &word(84)?.to_le_bytes() {
        b"DXT1" => (128, Pixels::Bc1),
        b"DXT2" | b"DXT3" => (128, Pixels::Bc2),
        b"DXT4" | b"DXT5" => (128, Pixels::Bc3),
        b"DX10" => (
            148,
            match word(128)? {
                28 | 29 => Pixels::Plain([0, 1, 2], Some(3)),
                87 | 91 => Pixels::Plain([2, 1, 0], Some(3)),
                88 | 93 => Pixels::Plain([2, 1, 0], None),
                71 | 72 => Pixels::Bc1,
                74 | 75 => Pixels::Bc2,
                77 | 78 => Pixels::Bc3,
                98 | 99 => Pixels::Bc7,
                _ => return Err(unread()),
            },
        ),
        // No code: the masks say which byte is which color.
        [0, 0, 0, 0] if word(88)? == 32 => {
            let byte = |at: usize| -> Result<Option<usize>, String> {
                let mask = word(at)?;
                Ok((0..4).find(|k| mask == 0xff << (8 * k)))
            };
            let color = |at: usize| byte(at)?.ok_or_else(unread);
            // The alpha mask only counts if the flags say there is alpha.
            let alpha = if word(80)? & 1 == 0 { None } else { byte(104)? };
            (
                128,
                Pixels::Plain([color(92)?, color(96)?, color(100)?], alpha),
            )
        }
        _ => return Err(unread()),
    };
    let (columns, rows) = (w.div_ceil(4), h.div_ceil(4));
    let size = match pixels {
        Pixels::Plain(..) => w * h * 4,
        Pixels::Bc1 => columns * rows * 8,
        _ => columns * rows * 16,
    };
    let data = file
        .get(data..data + size)
        .ok_or("the picture is cut short")?;

    let mut rgba = vec![0; w * h * 4];
    let (block_bytes, decode): (usize, DecodeBlock) = match pixels {
        Pixels::Plain(colors, alpha) => {
            for (to, from) in rgba
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(data.as_chunks::<4>().0)
            {
                let [r, g, b] = colors.map(|k| from[k]);
                *to = [r, g, b, alpha.map_or(255, |k| from[k])];
            }
            return Ok((width, height, rgba));
        }
        Pixels::Bc1 => (8, bcdec_rs::bc1),
        Pixels::Bc2 => (16, bcdec_rs::bc2),
        Pixels::Bc3 => (16, bcdec_rs::bc3),
        Pixels::Bc7 => (16, bcdec_rs::bc7),
    };
    let mut block = [0; 64];
    for (i, bytes) in data.chunks_exact(block_bytes).enumerate() {
        decode(bytes, &mut block, 16);
        let (x, y) = (i % columns * 4, i / columns * 4);
        // A block at the edge can reach past the picture.
        let wide = (w - x).min(4) * 4;
        for (row, line) in block.as_chunks::<16>().0.iter().enumerate().take(h - y) {
            let at = ((y + row) * w + x) * 4;
            rgba[at..at + wide].copy_from_slice(&line[..wide]);
        }
    }
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dds(width: u32, height: u32, code: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut file = vec![0; 128];
        file[..4].copy_from_slice(b"DDS ");
        file[12..16].copy_from_slice(&height.to_le_bytes());
        file[16..20].copy_from_slice(&width.to_le_bytes());
        file[84..88].copy_from_slice(code);
        file.extend(data);
        file
    }

    /// A block of colors that is red all over.
    const RED: [u8; 8] = [0x00, 0xf8, 0x00, 0xf8, 0, 0, 0, 0];

    #[test]
    fn block_pictures_have_their_colors_and_alpha() {
        // BC1, and more data after the first level, as mip levels are.
        let file = dds(4, 4, b"DXT1", &[RED, [0xff; 8]].concat());
        assert_eq!(decode_dds(&file), Ok((4, 4, [255, 0, 0, 255].repeat(16))));
        // BC3: a block of alpha 128, then the colors.
        let alpha = [128, 128, 0, 0, 0, 0, 0, 0];
        let file = dds(4, 4, b"DXT5", &[alpha, RED].concat());
        assert_eq!(decode_dds(&file), Ok((4, 4, [255, 0, 0, 128].repeat(16))));
        // BC2: four bits of alpha a pixel.
        let file = dds(4, 4, b"DXT3", &[[0xff; 8], RED].concat());
        assert_eq!(decode_dds(&file), Ok((4, 4, [255, 0, 0, 255].repeat(16))));
    }

    #[test]
    fn a_picture_that_does_not_fill_its_last_blocks_is_cut_to_its_size() {
        let blue = [0x1f, 0x00, 0x1f, 0x00, 0, 0, 0, 0];
        let (w, h, rgba) = decode_dds(&dds(6, 2, b"DXT1", &[RED, blue].concat())).unwrap();
        assert_eq!((w, h), (6, 2));
        let row = [[255, 0, 0, 255].repeat(4), [0, 0, 255, 255].repeat(2)].concat();
        assert_eq!(rgba, row.repeat(2));
    }

    #[test]
    fn plain_pixels_are_read_by_their_masks() {
        let mut file = dds(1, 1, &[0; 4], &[10, 20, 30, 40]);
        file[80..84].copy_from_slice(&0x41_u32.to_le_bytes());
        file[88..92].copy_from_slice(&32_u32.to_le_bytes());
        for (at, mask) in [
            (92, 0x00ff_0000_u32),
            (96, 0xff00),
            (100, 0xff),
            (104, 0xff00_0000),
        ] {
            file[at..at + 4].copy_from_slice(&mask.to_le_bytes());
        }
        assert_eq!(decode_dds(&file), Ok((1, 1, vec![30, 20, 10, 40])));
        // Without the flag for alpha the fourth byte is nothing.
        file[80] = 0x40;
        assert_eq!(decode_dds(&file), Ok((1, 1, vec![30, 20, 10, 255])));
        // A mask that is not a whole byte is not guessed at.
        file[92..96].copy_from_slice(&0x3ff_u32.to_le_bytes());
        assert!(decode_dds(&file).is_err());
    }

    #[test]
    fn a_file_that_is_not_what_it_says_is_an_error() {
        assert!(decode_dds(b"").is_err());
        assert!(decode_dds(b"DDS ").is_err());
        assert!(decode_dds(&dds(4, 4, b"ATI2", &[0; 16])).is_err());
        assert!(decode_dds(&dds(8, 4, b"DXT1", &RED)).is_err());
        assert!(decode_dds(&dds(0, 4, b"DXT1", &RED)).is_err());
        assert!(decode_dds(&dds(u32::MAX, u32::MAX, b"DXT1", &RED)).is_err());
        assert!(decode_dds(&dds(4096, 4096, b"DXT1", &RED)).is_err());
    }
}
