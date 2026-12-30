//! A lossless WebP writer for the height tiles (VP8L, 8-bit RGB).
//!
//! A tile of heights is a smooth surface in the two lower bytes of a pixel, which the
//! filters and the one code of a PNG pack badly. Here each block of pixels has the
//! prediction that suits it best, and one of a few sets of codes, so even and rough ground
//! do not share theirs. A color with one value in a set takes no bits there, which is what
//! the upper bytes come to in most blocks. Repeats are not looked for: rough ground has none.
//! The tiles are 30 percent smaller than as PNG, and 4 percent larger than those of libwebp.
//!
//! The format: <https://developers.google.com/speed/webp/docs/webp_lossless_bitstream_specification>.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The side of a block is two to the power of this.
const BLOCK_BITS: u32 = 3;
const BLOCK: usize = 1 << BLOCK_BITS;
/// The most sets of codes in a tile.
const SETS: usize = 8;
/// How often the blocks are shared out among the sets again.
const ROUNDS: usize = 3;
/// What a value costs that a set does not have yet, in bits.
const NEW: f32 = 16.0;
/// The symbols of green: its values, and the lengths of repeats, which are never used.
const GREENS: usize = 256 + 24;
/// The predictions of the format that are tried. The others were never worth it on heights.
const MODES: [u8; 7] = [1, 2, 5, 7, 11, 12, 13];
/// The order in which the lengths of the codes for lengths are written.
const LENGTH_ORDER: [usize; 19] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// How often each value is in the three colors, in the order they are written: green, red
/// and blue.
type Counts = [[u32; 256]; 3];

/// Encodes `rgb` (`width * height * 3` bytes) as a WebP. `None` if the size does not match
/// the bytes or a side is not 1 to 16384.
pub(crate) fn encode_rgb(width: u32, height: u32, rgb: &[u8]) -> Option<Vec<u8>> {
    let sides = 1..=1_u32 << 14;
    let bytes = width as usize * height as usize * 3;
    if !sides.contains(&width) || !sides.contains(&height) || bytes != rgb.len() {
        return None;
    }
    let sizes = [width, height];
    let [width, height] = sizes.map(|side| side as usize);
    let pixels: Vec<[u8; 3]> = rgb
        .as_chunks()
        .0
        .iter()
        .map(|[r, g, b]| [*g, *r, *b])
        .collect();
    let across = width.div_ceil(BLOCK);
    let blocks = across * height.div_ceil(BLOCK);
    let block_of = |k: usize| k / width / BLOCK * across + k % width / BLOCK;
    let (left, modes) = predicted(&pixels, width, blocks, across);
    let sets = share_out(&left, width, blocks, across);
    let set_count = usize::from(sets.iter().copied().max().unwrap_or(0)) + 1;
    let mut counts = vec![[[0_u32; 256]; 3]; set_count];
    for (k, pixel) in left.iter().enumerate() {
        count(&mut counts[usize::from(sets[block_of(k)])], pixel);
    }
    let codes: Vec<[Code; 3]> = counts
        .iter()
        .map(|counts| [0, 1, 2].map(|c| Code::new(&counts[c])))
        .collect();

    let mut bits = Bits::default();
    bits.put(0x2f, 8);
    sizes.iter().for_each(|side| bits.put(side - 1, 14));
    // No alpha, version 0.
    bits.put(0, 4);
    // One transform, the prediction.
    bits.put(0b001, 3);
    bits.put(BLOCK_BITS - 2, 3);
    small_image(&mut bits, &modes);
    // No more transforms, no color cache, and more than one set of codes.
    bits.put(0b100, 3);
    bits.put(BLOCK_BITS - 2, 3);
    small_image(&mut bits, &sets);
    for codes in &codes {
        write_codes(&mut bits, codes);
    }
    for (k, pixel) in left.iter().enumerate() {
        let codes = &codes[usize::from(sets[block_of(k)])];
        for (code, value) in codes.iter().zip(pixel) {
            code.put(&mut bits, usize::from(*value));
        }
    }
    let data = bits.finish();
    let padded = data.len() + data.len() % 2;
    let mut out = Vec::with_capacity(padded + 20);
    out.extend(b"RIFF");
    out.extend((padded as u32 + 12).to_le_bytes());
    out.extend(b"WEBPVP8L");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out.resize(padded + 20, 0);
    Some(out)
}

fn count(counts: &mut Counts, pixel: &[u8; 3]) {
    for (counts, value) in counts.iter_mut().zip(pixel) {
        counts[usize::from(*value)] += 1;
    }
}

/// What is left of each pixel less its prediction, and the prediction of each block.
fn predicted(
    pixels: &[[u8; 3]],
    width: usize,
    blocks: usize,
    across: usize,
) -> (Vec<[u8; 3]>, Vec<u8>) {
    // About how many bits a value takes, small ones either way being the most.
    let cost: [f32; 256] = std::array::from_fn(|v| (1.0 + 2.0 * v.min(256 - v) as f32).log2());
    let height = pixels.len() / width;
    let mut out = vec![[0; 3]; pixels.len()];
    let mut modes = vec![0; blocks];
    for (block, best) in modes.iter_mut().enumerate() {
        let (x0, y0) = (block % across * BLOCK, block / across * BLOCK);
        // All modes look at the same neighbors. Visit the pixel once, keeping a
        // separate sum in scan order for each mode so ties still go to the first.
        let mut sums = [0.0_f32; MODES.len()];
        let mut tried = [[[0_u8; 3]; MODES.len()]; BLOCK * BLOCK];
        for y in y0..(y0 + BLOCK).min(height) {
            for x in x0..(x0 + BLOCK).min(width) {
                let k = y * width + x;
                let guesses = guesses(pixels, width, x, y);
                let here = &mut tried[(y - y0) * BLOCK + x - x0];
                for m in 0..MODES.len() {
                    let left = [0, 1, 2].map(|c| pixels[k][c].wrapping_sub(guesses[m][c]));
                    sums[m] += left.iter().map(|v| cost[usize::from(*v)]).sum::<f32>();
                    here[m] = left;
                }
            }
        }
        let mode = (0..MODES.len())
            .min_by(|&a, &b| sums[a].total_cmp(&sums[b]))
            .unwrap_or(0);
        *best = MODES[mode];
        for y in y0..(y0 + BLOCK).min(height) {
            for x in x0..(x0 + BLOCK).min(width) {
                out[y * width + x] = tried[(y - y0) * BLOCK + x - x0][mode];
            }
        }
    }
    (out, modes)
}

/// The predictions of a pixel from those before it, in the order of MODES.
#[inline]
fn guesses(pixels: &[[u8; 3]], width: usize, x: usize, y: usize) -> [[u8; 3]; MODES.len()] {
    let k = y * width + x;
    // The format fixes the first row and the first column.
    if k == 0 {
        return [[0; 3]; MODES.len()];
    }
    if y == 0 {
        return [pixels[k - 1]; MODES.len()];
    }
    let up = pixels[k - width];
    if x == 0 {
        return [up; MODES.len()];
    }
    // After the last pixel of the row above comes the first of this one.
    let (left, corner, next) = (pixels[k - 1], pixels[k - width - 1], pixels[k - width + 1]);
    let mean = |a: u8, b: u8| a.midpoint(b);
    let full =
        |a: u8, b: u8, c: u8| (i16::from(a) + i16::from(b) - i16::from(c)).clamp(0, 255) as u8;
    MODES.map(|mode| match mode {
        1 => left,
        2 => up,
        5 => [0, 1, 2].map(|c| mean(mean(left[c], next[c]), up[c])),
        7 => [0, 1, 2].map(|c| mean(left[c], up[c])),
        11 => {
            let apart = |a: [u8; 3]| {
                (0..3)
                    .map(|c| u32::from(a[c].abs_diff(corner[c])))
                    .sum::<u32>()
            };
            // Left if the guess of `left + up - corner` is nearer to it.
            if apart(up) < apart(left) { left } else { up }
        }
        12 => [0, 1, 2].map(|c| full(left[c], up[c], corner[c])),
        _ => [0, 1, 2].map(|c| {
            let mean = i16::from(mean(left[c], up[c]));
            (mean + (mean - i16::from(corner[c])) / 2).clamp(0, 255) as u8
        }),
    })
}

/// The set of codes of each block: at first by how much is left in it, then each block
/// goes to the set that has it in the fewest bits. The sets are numbered without gaps.
fn share_out(left: &[[u8; 3]], width: usize, blocks: usize, across: usize) -> Vec<u8> {
    let height = left.len() / width;
    let pixels = |block: usize| {
        let (x0, y0) = (block % across * BLOCK, block / across * BLOCK);
        (y0..(y0 + BLOCK).min(height))
            .flat_map(move |y| &left[y * width + x0..y * width + (x0 + BLOCK).min(width)])
    };
    let much = |block: usize| -> u32 {
        pixels(block)
            .flatten()
            .map(|v| u32::from((*v).min(v.wrapping_neg())))
            .sum()
    };
    // Blocks whose upper bytes are all as predicted have sets of their own, where those
    // bytes take no bits.
    let (calm, others): (Vec<usize>, Vec<usize>) =
        (0..blocks).partition(|block| pixels(*block).all(|[g, r, _]| *g == 0 && *r == 0));
    let mut sets = vec![0_u8; blocks];
    for (mut group, first) in [(calm, 0), (others, SETS / 2)] {
        group.sort_by_cached_key(|block| much(*block));
        let count = group.len();
        for (place, block) in group.into_iter().enumerate() {
            sets[block] = (first + place * (SETS / 2) / count) as u8;
        }
    }
    for _ in 0..ROUNDS {
        let mut counts = vec![[[0_u32; 256]; 3]; SETS];
        for (block, set) in sets.iter().enumerate() {
            pixels(block).for_each(|pixel| count(&mut counts[usize::from(*set)], pixel));
        }
        // The bits of each value in each set. The only value of a color takes none, and one
        // that is not in the set yet takes many.
        // Store the costs of one value together across sets, in the order read below.
        let mut costs = vec![[[NEW; SETS]; 256]; 3];
        for (set, channels) in counts.iter().enumerate() {
            for (costs, counts) in costs.iter_mut().zip(channels) {
                if counts.iter().filter(|n| **n > 0).count() < 2 {
                    let all = counts.iter().sum::<u32>() as f32;
                    for (cost, &n) in costs.iter_mut().zip(counts) {
                        cost[set] = if n > 0 { 0.0 } else { all.max(NEW) };
                    }
                } else {
                    for (cost, length) in costs.iter_mut().zip(lengths(counts, 15)) {
                        if length > 0 {
                            cost[set] = f32::from(length);
                        }
                    }
                }
            }
        }
        for (block, set) in sets.iter_mut().enumerate() {
            let mut sums = [0.0_f32; SETS];
            for [g, r, b] in pixels(block) {
                let green = &costs[0][usize::from(*g)];
                let red = &costs[1][usize::from(*r)];
                let blue = &costs[2][usize::from(*b)];
                for i in 0..SETS {
                    sums[i] += green[i] + red[i] + blue[i];
                }
            }
            let least = (0..SETS).min_by(|a, b| sums[*a].total_cmp(&sums[*b]));
            *set = least.unwrap_or(0) as u8;
        }
    }
    let mut numbers = [None; SETS];
    let mut next = 0;
    for set in &mut sets {
        *set = *numbers[usize::from(*set)].get_or_insert_with(|| {
            next += 1;
            next - 1
        });
    }
    sets
}

/// Writes an image of its own with a value for each block, in green.
fn small_image(bits: &mut Bits, values: &[u8]) {
    let mut counts = [0_u32; 256];
    values.iter().for_each(|v| counts[usize::from(*v)] += 1);
    let mut none = [0_u32; 256];
    none[0] = 1;
    let codes = [Code::new(&counts), Code::new(&none), Code::new(&none)];
    // No color cache.
    bits.put(0, 1);
    write_codes(bits, &codes);
    values
        .iter()
        .for_each(|v| codes[0].put(bits, usize::from(*v)));
}

/// Writes a set of codes: green, red, blue, and those of alpha and of repeats, where each has
/// one value, so that they take no bits.
fn write_codes(bits: &mut Bits, codes: &[Code; 3]) {
    codes[0].write(bits, GREENS);
    codes[1].write(bits, 256);
    codes[2].write(bits, 256);
    // One symbol of one bit: 0. No alpha means that it is not read.
    bits.put(0b0001, 4);
    bits.put(0b0001, 4);
}

/// A prefix code: the length of the code of each symbol, 0 for one that is not there, and
/// the code itself with its first bit lowest.
struct Code {
    lengths: Vec<u8>,
    codes: Vec<u16>,
    /// The symbols that are there, if they are only one or two.
    few: Option<Vec<usize>>,
}

impl Code {
    fn new(counts: &[u32]) -> Self {
        let there: Vec<usize> = (0..counts.len()).filter(|k| counts[*k] > 0).collect();
        let mut code = Self::with_lengths(lengths(counts, 15));
        code.few = (there.len() <= 2).then_some(there);
        code
    }

    fn with_lengths(lengths: Vec<u8>) -> Self {
        let mut codes = vec![0; lengths.len()];
        let mut next = 0_u16;
        for length in 1..=15_u8 {
            for (k, _) in lengths.iter().enumerate().filter(|(_, l)| **l == length) {
                codes[k] = next.reverse_bits() >> (16 - u32::from(length));
                next = next.wrapping_add(1);
            }
            next <<= 1;
        }
        Self {
            lengths,
            codes,
            few: None,
        }
    }

    fn put(&self, bits: &mut Bits, symbol: usize) {
        // The only symbol takes none.
        if self.few.as_ref().is_none_or(|few| few.len() > 1) {
            bits.put(
                u32::from(self.codes[symbol]),
                u32::from(self.lengths[symbol]),
            );
        }
    }

    /// Writes the code for an alphabet of `size` symbols, of which those after ours are not there.
    fn write(&self, bits: &mut Bits, size: usize) {
        if let Some(few) = &self.few {
            let first = few.first().copied().unwrap_or(0) as u32;
            bits.put(1, 1);
            bits.put(u32::from(few.len() > 1), 1);
            // The first with 8 bits.
            bits.put(1, 1);
            bits.put(first, 8);
            if let Some(second) = few.get(1) {
                bits.put(*second as u32, 8);
            }
            return;
        }
        // The lengths as symbols, each with its extra bits and how many. Runs are one symbol.
        let mut lengths_of_all = self.lengths.clone();
        lengths_of_all.resize(size, 0);
        let mut symbols: Vec<(usize, u32, u32)> = Vec::new();
        let mut rest = &lengths_of_all[..];
        // What a repeat at the start would repeat.
        let mut last = 8;
        while let Some(length) = rest.first().copied() {
            let run = rest.iter().take_while(|l| **l == length).count();
            let (symbol, taken) = match (length, run) {
                (0, 11..) => ((18, run.min(138) as u32 - 11, 7), run.min(138)),
                (0, 3..) => ((17, run as u32 - 3, 3), run),
                (l, 3..) if l == last => ((16, run.min(6) as u32 - 3, 2), run.min(6)),
                (l, _) => ((usize::from(l), 0, 0), 1),
            };
            if length > 0 {
                last = length;
            }
            symbols.push(symbol);
            rest = &rest[taken..];
        }
        let mut counts = [0_u32; 19];
        symbols.iter().for_each(|(s, _, _)| counts[*s] += 1);
        // A code needs two symbols to have a first bit.
        if counts.iter().filter(|n| **n > 0).count() < 2 {
            let other = usize::from(counts[0] > 0);
            counts[other] += 1;
        }
        let code = Self::with_lengths(lengths(&counts, 7));
        let most = LENGTH_ORDER
            .iter()
            .rposition(|k| code.lengths[*k] > 0)
            .unwrap_or(0)
            + 1;
        let most = most.max(4);
        bits.put(0, 1);
        bits.put(most as u32 - 4, 4);
        for k in &LENGTH_ORDER[..most] {
            bits.put(u32::from(code.lengths[*k]), 3);
        }
        // All of the alphabet follows.
        bits.put(0, 1);
        for (symbol, more, count) in symbols {
            code.put(bits, symbol);
            bits.put(more, count);
        }
    }
}

/// The lengths of a Huffman code for symbols that are there so often, `most` at most.
fn lengths(counts: &[u32], most: u8) -> Vec<u8> {
    let mut counts = counts.to_vec();
    loop {
        // Each node has the number of the one above it.
        let mut heap: BinaryHeap<Reverse<(u32, usize)>> = (0..counts.len())
            .filter(|k| counts[*k] > 0)
            .map(|k| Reverse((counts[k], k)))
            .collect();
        let mut above = vec![0_usize; counts.len() * 2];
        let mut next = counts.len();
        while heap.len() > 1 {
            let (Some(Reverse(a)), Some(Reverse(b))) = (heap.pop(), heap.pop()) else {
                break;
            };
            above[a.1] = next;
            above[b.1] = next;
            heap.push(Reverse((a.0 + b.0, next)));
            next += 1;
        }
        let mut deep = vec![0_u8; next];
        for k in (0..next.saturating_sub(1)).rev() {
            if above[k] > 0 {
                deep[k] = deep[above[k]] + 1;
            }
        }
        deep.truncate(counts.len());
        if deep.iter().all(|d| *d <= most) {
            return deep;
        }
        // Nearer to each other, the rare ones come up.
        for n in counts.iter_mut().filter(|n| **n > 0) {
            *n = *n / 2 + 1;
        }
    }
}

/// Bits, the first lowest in its byte.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        self.held |= u64::from(value) << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.held as u8);
        }
        self.out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use image_webp::WebPDecoder;

    use super::*;

    /// The width and the pixels of what [`encode_rgb`] wrote, by a decoder that is not ours.
    pub(crate) fn decode_rgb(webp: &[u8]) -> (usize, Vec<u8>) {
        let mut decoder = WebPDecoder::new(Cursor::new(webp)).unwrap();
        assert!(!decoder.has_alpha());
        let mut rgb = vec![0; decoder.output_buffer_size().unwrap()];
        decoder.read_image(&mut rgb).unwrap();
        (decoder.dimensions().0 as usize, rgb)
    }

    /// Encodes an image and checks that the same comes out. Gives the size of the file.
    fn there_and_back(width: u32, height: u32, rgb: &[u8]) -> usize {
        let webp = encode_rgb(width, height, rgb).unwrap();
        let (got_width, got) = decode_rgb(&webp);
        assert_eq!(got_width, width as usize);
        assert!(got == rgb, "{width} x {height}");
        webp.len()
    }

    /// Bytes that look random.
    fn noise(count: usize) -> Vec<u8> {
        let mut state = 1_u32;
        let next = |_| {
            state = state.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
            (state >> 24) as u8
        };
        (0..count).map(next).collect()
    }

    #[test]
    fn equal_predictions_use_the_first_mode_even_in_partial_blocks() {
        let (left, modes) = predicted(&[[0; 3]; 11 * 9], 11, 4, 2);
        assert_eq!(modes, [MODES[0]; 4]);
        assert_eq!(left, [[0; 3]; 11 * 9]);
    }

    #[test]
    fn any_pixels_come_back_as_they_were() {
        // Sides that end within a block, and those of one pixel.
        for (width, height) in [(1, 1), (1, 9), (9, 1), (2, 2), (8, 8), (37, 21), (300, 5)] {
            let count = (width * height * 3) as usize;
            there_and_back(width, height, &noise(count));
            there_and_back(width, height, &vec![0; count]);
            there_and_back(width, height, &vec![255; count]);
            // Two values, and runs of many lengths.
            let two: Vec<u8> = noise(count).iter().map(|v| v % 2 * 7).collect();
            there_and_back(width, height, &two);
            let runs: Vec<u8> = (0..count).map(|k| ((k * k) / 90) as u8).collect();
            there_and_back(width, height, &runs);
        }
    }

    #[test]
    fn heights_take_few_bits_and_level_ground_none() {
        let tile = |height: &dyn Fn(f32, f32) -> f32| -> Vec<u8> {
            let places = (0..256 * 256).map(|k| ((k % 256) as f32, (k / 256) as f32));
            let stored = places.map(|(x, z)| (100_000.0 + height(x, z) * 10.0) as u32);
            stored
                .flat_map(|v| v.to_be_bytes().into_iter().skip(1))
                .collect()
        };
        let level = there_and_back(256, 256, &tile(&|_, _| 12.0));
        assert!(level < 400, "{level}");
        // Hills of 100 m, over many steps of the middle byte.
        let hills = tile(&|x, z| 50.0 * (x / 20.0).sin() * (z / 31.0).cos());
        let (webp, png) = (there_and_back(256, 256, &hills), 256 * 256 * 3);
        assert!(webp < png / 7, "{webp}");
    }

    #[test]
    fn a_rare_value_has_a_code_that_is_not_too_long() {
        // Fibonacci numbers make the longest codes.
        let mut counts = vec![1_u32, 1];
        while counts.len() < 40 {
            counts.push(counts[counts.len() - 1] + counts[counts.len() - 2]);
        }
        for most in [7, 15] {
            let lengths = lengths(&counts, most);
            assert!(
                lengths.iter().all(|l| (1..=most).contains(l)),
                "{lengths:?}"
            );
            // A full code: every string of bits means something.
            let used: u32 = lengths.iter().map(|l| 1 << (most - l)).sum();
            assert_eq!(used, 1 << most);
        }
    }

    #[test]
    fn a_size_that_does_not_match_is_refused() {
        assert!(encode_rgb(2, 2, &[0; 11]).is_none());
        assert!(encode_rgb(0, 2, &[]).is_none());
        assert!(encode_rgb(16_385, 1, &[0; 16_385 * 3]).is_none());
    }
}
