//! Specks of the painting: ponds and islets too small to be meant.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rayon::prelude::*;

use super::bitmap::Bitmap;

/// A pond of the picture smaller than this many pixels is not a lake: it is
/// a speck in the painting. At most 64, the reach of a [`Speck`].
pub(super) const SPECK_PIXELS: usize = 64;

/// Removes the specks: ponds not joined to the sea, of fewer than [`SPECK_PIXELS`]
/// pixels, become land, and land of that size in the sea becomes sea. What touches the edge
/// goes on past it and stays.
///
/// Every speck is that of the picture as it was, whatever becomes of its neighbors, so
/// they are looked for side by side and turned over at the end.
pub(super) fn fill(land: &mut Bitmap) {
    let (width, height) = (land.width(), land.height());
    if width < 3 || height < 3 {
        return;
    }
    let stride = land.row(0).len();
    let mut turned: Vec<AtomicU64> = Vec::new();
    turned.resize_with(stride * height, AtomicU64::default);
    (1..height - 1).into_par_iter().for_each(|y| {
        let (above, row) = (land.row(y - 1), land.row(y));
        let mut before = row[0] & 1;
        for (n, (&here, &above)) in row.iter().zip(above).enumerate() {
            let left = here << 1 | before;
            before = here >> 63;
            // Unlike the pixels above and to the left: the first of its piece has to be so.
            let mut first = (here ^ left) & (here ^ above);
            while first != 0 {
                let x = n * 64 + first.trailing_zeros() as usize;
                first &= first - 1;
                if x + 1 < width
                    && let Some(speck) = Speck::from_first(land, x, y)
                {
                    speck.pixels().for_each(|(x, y)| {
                        turned[y * stride + x / 64].fetch_or(1 << (x % 64), Relaxed);
                    });
                }
            }
        }
    });
    land.rows_mut()
        .zip(turned.par_chunks_mut(stride))
        .for_each(|(row, turned)| {
            for (word, turned) in row.iter_mut().zip(turned) {
                *word ^= *turned.get_mut();
            }
        });
}

/// The pixels of a speck.
struct Speck {
    found: [(usize, usize); SPECK_PIXELS],
    count: usize,
}

impl Speck {
    /// The piece whose first pixel, by row and then by column, is `(x, y)`, if it is a
    /// speck. A larger piece is given up as soon as it is known to be one.
    fn from_first(land: &Bitmap, x: usize, y: usize) -> Option<Self> {
        let kind = land.get(x, y);
        let mut speck = Self {
            found: [(x, y); SPECK_PIXELS],
            count: 1,
        };
        // A row of these for each row from the first on; the first pixel is in the middle.
        let mut seen = [0_u128; SPECK_PIXELS];
        seen[0] = 1 << SPECK_PIXELS;
        let mut next = 0;
        while next < speck.count {
            let (i, j) = speck.found[next];
            next += 1;
            if i == 0 || j == 0 || i + 1 == land.width() || j + 1 == land.height() {
                return None;
            }
            for (i, j) in [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)] {
                if land.get(i, j) != kind {
                    continue;
                }
                if (j, i) < (y, x) {
                    // Another pixel is the first of this piece.
                    return None;
                }
                let bit = 1 << (i + SPECK_PIXELS - x);
                if seen[j - y] & bit == 0 {
                    if speck.count + 1 == SPECK_PIXELS {
                        return None;
                    }
                    seen[j - y] |= bit;
                    speck.found[speck.count] = (i, j);
                    speck.count += 1;
                }
            }
        }
        Some(speck)
    }

    fn pixels(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.found[..self.count].iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same by filling every piece of the picture, however large, one after the other.
    fn piece_by_piece(land: &Bitmap) -> Bitmap {
        let (w, h) = (land.width(), land.height());
        let mut out = land.clone();
        let mut seen = Bitmap::new(w, h);
        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
            if seen.get(x, y) {
                continue;
            }
            seen.set(x, y, true);
            let mut piece = vec![(x, y)];
            let mut next = 0;
            while next < piece.len() {
                let (i, j) = piece[next];
                next += 1;
                for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (i, j) = (i.wrapping_add_signed(di), j.wrapping_add_signed(dj));
                    if i < w && j < h && !seen.get(i, j) && land.get(i, j) == land.get(x, y) {
                        seen.set(i, j, true);
                        piece.push((i, j));
                    }
                }
            }
            let at_edge = |&(i, j): &(usize, usize)| i == 0 || j == 0 || i + 1 == w || j + 1 == h;
            if piece.len() < SPECK_PIXELS && !piece.iter().any(at_edge) {
                piece
                    .iter()
                    .for_each(|&(i, j)| out.set(i, j, !land.get(x, y)));
            }
        }
        out
    }

    #[test]
    fn any_painting_loses_the_specks_that_filling_every_piece_finds() {
        let mut seed = 7_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 16
        };
        for (w, h) in [
            (1, 5),
            (5, 2),
            (3, 3),
            (64, 40),
            (65, 9),
            (130, 90),
            (200, 128),
        ] {
            // From dust to blots: specks of every size and shape, and pieces just too large.
            for blot in [1, 2, 3, 5] {
                for share in [20, 40, 50, 60, 80] {
                    let cells: Vec<bool> = (0..w * h).map(|_| random() % 100 < share).collect();
                    let mut land = Bitmap::from_fn(w, h, |x, y| cells[y / blot * w + x / blot]);
                    let expected = piece_by_piece(&land);
                    fill(&mut land);
                    assert!(land == expected, "{w} x {h}, {blot}, {share} percent");
                }
            }
        }
    }

    #[test]
    fn a_piece_of_as_many_pixels_as_a_lake_has_stays_whatever_its_shape() {
        // Lines as long as the reach, in both directions, and a hook back up beside its start.
        for (length, stays) in [(SPECK_PIXELS - 1, false), (SPECK_PIXELS, true)] {
            let across = Bitmap::from_fn(200, 9, |x, y| y == 4 && (70..70 + length).contains(&x));
            let down = Bitmap::from_fn(9, 200, |x, y| x == 4 && (70..70 + length).contains(&y));
            let hook = Bitmap::from_fn(99, 99, |x, y| {
                x == 50 && (20..50).contains(&y) || y == 49 && (50 + 30 - length..50).contains(&x)
            });
            for mut land in [across, down, hook] {
                assert_eq!(land.count(), length);
                fill(&mut land);
                assert_eq!(land.count(), if stays { length } else { 0 });
            }
        }
    }
}
