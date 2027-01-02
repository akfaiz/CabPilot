//! The pieces the land of a picture is made of.

use std::ops::Range;

use super::bitmap::Bitmap;

/// One component of land of the window: its pixels, and where they are.
pub(super) struct Piece {
    pub(super) pixels: usize,
    pub(super) sum: [f64; 2],
    pub(super) low: [usize; 2],
    pub(super) high: [usize; 2],
}

/// Pixels of one piece side by side in a row, from the first up to before the last.
struct Run {
    from: u32,
    to: u32,
    id: u32,
}

/// Which piece each pixel is part of. It is kept by runs: a coast has few to a row, and a
/// number for every pixel would take 32 times the memory of the picture.
pub(super) struct Labels {
    /// Where the runs of each row begin, and the end of the last.
    rows: Vec<usize>,
    runs: Vec<Run>,
}

impl Labels {
    /// Labels the land by the piece it is part of, from 1 on in the order of their first
    /// pixels. Pixels that touch at a corner only are not joined.
    pub(super) fn new(land: &Bitmap) -> (Self, Vec<Piece>) {
        let mut rows = vec![0];
        let mut runs: Vec<Run> = Vec::new();
        // The run each one is joined to, which is never after it.
        let mut parent: Vec<usize> = Vec::new();
        for y in 0..land.height() {
            let first = runs.len();
            let mut above = rows[y.saturating_sub(1)];
            let mut x = land.next(0, y, true);
            while x < land.width() {
                let to = land.next(x, y, false);
                let run = runs.len();
                parent.push(run);
                while above < first && runs[above].to as usize <= x {
                    above += 1;
                }
                // The last one that touches may touch the next run too.
                let mut other = above;
                while other < first && (runs[other].from as usize) < to {
                    let (a, b) = (root(&mut parent, run), root(&mut parent, other));
                    parent[a.max(b)] = a.min(b);
                    other += 1;
                }
                runs.push(Run {
                    from: x as u32,
                    to: to as u32,
                    id: 0,
                });
                x = land.next(to, y, true);
            }
            rows.push(runs.len());
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for (y, row) in rows.windows(2).enumerate() {
            for k in row[0]..row[1] {
                let root = root(&mut parent, k);
                if root == k {
                    pieces.push(Piece {
                        pixels: 0,
                        sum: [0.0; 2],
                        low: [usize::MAX; 2],
                        high: [0; 2],
                    });
                    runs[k].id = pieces.len() as u32;
                } else {
                    runs[k].id = runs[root].id;
                }
                let (from, to) = (runs[k].from as usize, runs[k].to as usize);
                let piece = &mut pieces[runs[k].id as usize - 1];
                piece.pixels += to - from;
                piece.sum[0] += ((from + to - 1) * (to - from) / 2) as f64;
                piece.sum[1] += (y * (to - from)) as f64;
                piece.low = [piece.low[0].min(from), piece.low[1].min(y)];
                piece.high = [piece.high[0].max(to - 1), piece.high[1].max(y)];
            }
        }
        (Self { rows, runs }, pieces)
    }

    /// The piece of a pixel, 0 for the sea.
    pub(super) fn at(&self, x: usize, y: usize) -> u32 {
        let row = &self.runs[self.rows[y]..self.rows[y + 1]];
        let run = row.get(row.partition_point(|run| run.to as usize <= x));
        run.filter(|run| run.from as usize <= x)
            .map_or(0, |run| run.id)
    }

    /// How many pixels of each of the `pieces` go on for `reach` pixels to all four sides.
    pub(super) fn broad_pixels(&self, pieces: usize, reach: usize) -> Vec<usize> {
        let mut broad = vec![0; pieces];
        let height = self.rows.len() - 1;
        for y in reach..height.saturating_sub(reach) {
            for (across, id) in self.in_row(y) {
                // What is left of the run when those above and below are as broad there.
                let inside = across.start + reach..across.end.saturating_sub(reach);
                let mut left: Vec<_> = std::iter::once(inside).collect();
                for near in (y - reach..=y + reach).filter(|near| *near != y) {
                    left = left
                        .iter()
                        .flat_map(|part| self.covered(near, part.clone(), id))
                        .collect();
                }
                broad[id as usize - 1] += left.iter().map(ExactSizeIterator::len).sum::<usize>();
            }
        }
        broad
    }

    /// The parts of some columns that a piece has in a row.
    fn covered(
        &self,
        y: usize,
        columns: Range<usize>,
        id: u32,
    ) -> impl Iterator<Item = Range<usize>> + '_ {
        let row = &self.runs[self.rows[y]..self.rows[y + 1]];
        let first = row.partition_point(|run| run.to as usize <= columns.start);
        let Range { start, end } = columns;
        row[first..]
            .iter()
            .take_while(move |run| (run.from as usize) < end)
            .filter(move |run| run.id == id)
            .map(move |run| start.max(run.from as usize)..end.min(run.to as usize))
    }

    /// The pixels of a row that are land, side by side, and their piece.
    pub(super) fn in_row(&self, y: usize) -> impl Iterator<Item = (Range<usize>, u32)> + '_ {
        self.runs[self.rows[y]..self.rows[y + 1]]
            .iter()
            .map(|run| (run.from as usize..run.to as usize, run.id))
    }
}

fn root(parent: &mut [usize], mut k: usize) -> usize {
    while parent[k] != k {
        parent[k] = parent[parent[k]];
        k = parent[k];
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same by filling one piece after the other, pixel by pixel.
    fn filled(land: &Bitmap) -> (Vec<u32>, Vec<Piece>) {
        let (w, h) = (land.width(), land.height());
        let mut label = vec![0; w * h];
        let mut pieces = Vec::new();
        for start in 0..w * h {
            if label[start] != 0 || !land.get(start % w, start / w) {
                continue;
            }
            let id = pieces.len() as u32 + 1;
            let mut piece = Piece {
                pixels: 0,
                sum: [0.0; 2],
                low: [usize::MAX; 2],
                high: [0; 2],
            };
            label[start] = id;
            let mut stack = vec![(start % w, start / w)];
            while let Some((i, j)) = stack.pop() {
                piece.pixels += 1;
                piece.sum = [piece.sum[0] + i as f64, piece.sum[1] + j as f64];
                piece.low = [piece.low[0].min(i), piece.low[1].min(j)];
                piece.high = [piece.high[0].max(i), piece.high[1].max(j)];
                for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (i, j) = (i.wrapping_add_signed(di), j.wrapping_add_signed(dj));
                    if i < w && j < h && label[j * w + i] == 0 && land.get(i, j) {
                        label[j * w + i] = id;
                        stack.push((i, j));
                    }
                }
            }
            pieces.push(piece);
        }
        (label, pieces)
    }

    #[test]
    fn any_land_has_the_pieces_that_filling_them_finds() {
        let mut seed = 11_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 16
        };
        for (w, h) in [
            (1, 1),
            (1, 9),
            (9, 1),
            (63, 20),
            (64, 20),
            (65, 20),
            (200, 90),
        ] {
            for share in [0, 10, 45, 60, 75, 100] {
                let pixels: Vec<bool> = (0..w * h).map(|_| random() % 100 < share).collect();
                let land = Bitmap::from_fn(w, h, |x, y| pixels[y * w + x]);
                let (labels, pieces) = Labels::new(&land);
                let (expected, filled) = filled(&land);
                assert!((0..w * h).all(|k| labels.at(k % w, k / w) == expected[k]));
                let all = |p: &Piece| (p.pixels, p.sum, p.low, p.high);
                assert!(pieces.iter().map(all).eq(filled.iter().map(all)));
                let in_rows = (0..h).flat_map(|y| labels.in_row(y));
                assert_eq!(
                    in_rows.map(|(run, _)| run.len()).sum::<usize>(),
                    land.count()
                );
            }
        }
    }

    #[test]
    fn a_pixel_is_broad_if_its_piece_goes_on_to_all_sides() {
        let mut seed = 7_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 16
        };
        for share in [50, 80, 95, 100] {
            let (w, h) = (130, 40);
            let pixels: Vec<bool> = (0..w * h).map(|_| random() % 100 < share).collect();
            let land = Bitmap::from_fn(w, h, |x, y| pixels[y * w + x]);
            let (labels, pieces) = Labels::new(&land);
            for reach in [1, 2] {
                // All in the same column, however the piece gets there, and the whole row.
                let mut expected = vec![0; pieces.len()];
                for y in reach..h - reach {
                    for x in reach..w - reach {
                        let id = labels.at(x, y);
                        let is_same = |x: usize, y: usize| labels.at(x, y) == id;
                        if id != 0
                            && (x - reach..=x + reach).all(|x| is_same(x, y))
                            && (y - reach..=y + reach).all(|y| is_same(x, y))
                        {
                            expected[id as usize - 1] += 1;
                        }
                    }
                }
                assert_eq!(labels.broad_pixels(pieces.len(), reach), expected);
            }
        }
    }
}
