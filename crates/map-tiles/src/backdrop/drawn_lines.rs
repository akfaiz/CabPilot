//! Lines the picture draws over its land in the color of the sea.
//!
//! American Truck Simulator draws the borders of the states so. They are 4 pixels wide and
//! join up over the whole land, where a strait or a fjord so narrow is short: in the
//! pictures of ETS2 and of four map mods none reaches a fiftieth of the picture.

use rayon::prelude::*;

use super::bitmap::Bitmap;

/// Sea that no square of this side fits in is narrow, in pixels.
const NARROW: usize = 7;
/// Narrow sea that reaches over this part of the picture is a drawn line.
const LINE_SHARE: usize = 32;
/// But never one that reaches over fewer pixels than this.
const LINE_LEAST: usize = 64;
/// The rows each thread looks at together.
const BAND_ROWS: usize = 256;
/// A picture with more pieces of narrow sea than this is not a drawing with lines.
const PIECES_MOST: usize = 4_000_000;

/// Pixels of narrow sea side by side in a row, from the first up to before the last.
#[derive(Clone, Copy)]
struct Piece {
    row: usize,
    from: usize,
    to: usize,
}

/// Makes land of the lines that a picture, whose longer side is `longest` pixels,
/// draws in the color of the sea.
pub(super) fn fill(land: &mut Bitmap, longest: usize) {
    let bands: Vec<usize> = (0..land.height()).step_by(BAND_ROWS).collect();
    let pieces: Vec<Vec<Piece>> = bands
        .into_par_iter()
        .map(|first| narrow_sea(land, first))
        .collect();
    if pieces.iter().map(Vec::len).sum::<usize>() > PIECES_MOST {
        return;
    }
    let pieces = pieces.concat();
    let least = (longest / LINE_SHARE).max(LINE_LEAST);
    for (piece, reach) in pieces.iter().zip(reaches(&pieces)) {
        if reach >= least {
            (piece.from..piece.to).for_each(|x| land.set(x, piece.row, true));
        }
    }
}

/// The narrow sea in the rows of a band, row by row.
fn narrow_sea(land: &Bitmap, first: usize) -> Vec<Piece> {
    let (width, height) = (land.width(), land.height());
    let end = (first + BAND_ROWS).min(height);
    // A square that covers a pixel of the band starts and ends at most so far outside it.
    let (low, high) = (
        first.saturating_sub(NARROW - 1),
        (end + NARROW - 1).min(height),
    );
    // How many rows down to this one have `NARROW` pixels of sea up to each column.
    let mut deep = vec![0_u8; width];
    let mut squares = vec![false; (high - low) * width];
    for (row, squares) in (low..high).zip(squares.chunks_exact_mut(width)) {
        let mut wide = 0;
        let land = land.row(row);
        for x in 0..width {
            wide = if land[x / 64] >> (x % 64) & 1 == 1 {
                0
            } else {
                (wide + 1).min(NARROW)
            };
            deep[x] = if wide == NARROW {
                (deep[x] + 1).min(NARROW as u8)
            } else {
                0
            };
            squares[x] = usize::from(deep[x]) == NARROW;
        }
    }
    // Back up: for how many more rows a square reaches over each column.
    let mut left = vec![0_u8; width];
    let mut out = Vec::new();
    for row in (low..high).rev() {
        let mut over = 0_usize;
        for x in (0..width).rev() {
            over = if squares[(row - low) * width + x] {
                NARROW
            } else {
                over.saturating_sub(1)
            };
            left[x] = if over > 0 {
                NARROW as u8
            } else {
                left[x].saturating_sub(1)
            };
        }
        if !(first..end).contains(&row) {
            continue;
        }
        let narrow = |x: usize| !land.get(x, row) && left[x] == 0;
        let mut x = 0;
        while x < width {
            let from = x;
            while x < width && narrow(x) {
                x += 1;
            }
            if x > from {
                out.push(Piece { row, from, to: x });
            }
            x += 1;
        }
    }
    out.sort_unstable_by_key(|piece| (piece.row, piece.from));
    out
}

/// How far what each piece is part of reaches, across or down, in pixels. Pieces that
/// touch, also at a corner, are parts of one.
fn reaches(pieces: &[Piece]) -> Vec<usize> {
    fn root(parent: &mut [usize], mut k: usize) -> usize {
        while parent[k] != k {
            parent[k] = parent[parent[k]];
            k = parent[k];
        }
        k
    }
    let mut parent: Vec<usize> = (0..pieces.len()).collect();
    let mut above = 0;
    for (k, piece) in pieces.iter().enumerate() {
        while pieces[above].row + 1 < piece.row
            || pieces[above].row + 1 == piece.row && pieces[above].to < piece.from
        {
            above += 1;
        }
        // The last one that touches may touch the next piece too.
        let mut other = above;
        while pieces[other].row + 1 == piece.row && pieces[other].from <= piece.to {
            let (a, b) = (root(&mut parent, k), root(&mut parent, other));
            parent[a.max(b)] = a.min(b);
            other += 1;
        }
    }
    let roots: Vec<usize> = (0..pieces.len()).map(|k| root(&mut parent, k)).collect();
    let mut boxes = vec![[usize::MAX, 0, usize::MAX, 0]; pieces.len()];
    for (piece, root) in pieces.iter().zip(&roots) {
        let [left, right, top, bottom] = &mut boxes[*root];
        (*left, *right) = ((*left).min(piece.from), (*right).max(piece.to));
        (*top, *bottom) = ((*top).min(piece.row), (*bottom).max(piece.row + 1));
    }
    let reach = |root: &usize| {
        let [left, right, top, bottom] = boxes[*root];
        (right - left).max(bottom - top)
    };
    roots.iter().map(reach).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 400;
    const H: usize = 600;

    /// A picture that is land but where `sea` says.
    fn picture(sea: impl Fn(usize, usize) -> bool) -> Bitmap {
        Bitmap::from_fn(W, H, |x, y| !sea(x, y))
    }

    fn filled(mut land: Bitmap) -> Bitmap {
        fill(&mut land, H);
        land
    }

    #[test]
    fn borders_drawn_in_the_color_of_the_sea_are_land() {
        // The sea on the left, and lines 4 pixels wide: across, down and aslant, over the
        // rows where one band ends and the next begins.
        let sea = |x: usize, _: usize| x < 40;
        let lines = |x: usize, y: usize| {
            (300..304).contains(&y)
                || (380..384).contains(&x)
                || (0..5).contains(&(x as i64 - y as i64 / 2 - 60))
        };
        let land = filled(picture(|x, y| sea(x, y) || lines(x, y)));
        let left = (0..W * H).filter(|k| !land.get(k % W, k / W) && !sea(k % W, k / W));
        // Where lines meet they may leave a speck.
        assert!(left.count() < 64);
        assert!((0..H).all(|y| (0..38).all(|x| !land.get(x, y))));
    }

    #[test]
    fn a_short_strait_and_a_broad_one_stay_sea() {
        let short = picture(|x, y| (100..104).contains(&x) && (250..310).contains(&y));
        assert_eq!(filled(short.clone()), short);
        let broad = picture(|x, _| (100..107).contains(&x));
        assert_eq!(filled(broad.clone()), broad);
        // Two broad waters with a narrows between them.
        let narrows = picture(|x, y| {
            (100..160).contains(&x) && !(280..320).contains(&y) || (128..132).contains(&x)
        });
        assert_eq!(filled(narrows.clone()), narrows);
    }

    #[test]
    fn a_picture_smaller_than_a_square_is_not_a_problem() {
        for (w, h) in [(1, 1), (3, 5), (300, 2)] {
            let mut land = Bitmap::new(w, h);
            fill(&mut land, w.max(h));
            assert_eq!(land.get(0, 0), w == 300);
        }
        fill(&mut Bitmap::new(0, 0), 0);
    }
}
