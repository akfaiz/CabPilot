//! A yes or no for every pixel, in one bit: a picture of a map mod has 900 million.

use rayon::prelude::*;

/// Every row starts in a word of its own, so that threads can write rows side by side.
/// The bits past the end of a row are 0.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bitmap {
    width: usize,
    height: usize,
    /// The words of a row, at least one.
    stride: usize,
    words: Vec<u64>,
}

impl Bitmap {
    /// All pixels unset.
    pub(super) fn new(width: usize, height: usize) -> Self {
        let stride = width.div_ceil(64).max(1);
        Self {
            width,
            height,
            stride,
            words: vec![0; stride * height],
        }
    }

    #[cfg(test)]
    pub(super) fn from_fn(
        width: usize,
        height: usize,
        is_set: impl Fn(usize, usize) -> bool,
    ) -> Self {
        let mut map = Self::new(width, height);
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            map.set(x, y, is_set(x, y));
        }
        map
    }

    pub(super) fn width(&self) -> usize {
        self.width
    }

    pub(super) fn height(&self) -> usize {
        self.height
    }

    /// The words of a row, the first pixel in the lowest bit.
    pub(super) fn row(&self, y: usize) -> &[u64] {
        &self.words[y * self.stride..][..self.stride]
    }

    /// The rows from the top, to write them side by side.
    pub(super) fn rows_mut(&mut self) -> impl IndexedParallelIterator<Item = &mut [u64]> {
        self.words.par_chunks_mut(self.stride)
    }

    #[inline]
    pub(super) fn get(&self, x: usize, y: usize) -> bool {
        debug_assert!(x < self.width);
        self.words[y * self.stride + x / 64] >> (x % 64) & 1 == 1
    }

    #[inline]
    pub(super) fn set(&mut self, x: usize, y: usize, value: bool) {
        debug_assert!(x < self.width);
        let word = &mut self.words[y * self.stride + x / 64];
        *word = *word & !(1 << (x % 64)) | u64::from(value) << (x % 64);
    }

    /// The first pixel of a row from `x` on that is as `value` says, or the width without one.
    pub(super) fn next(&self, x: usize, y: usize, value: bool) -> usize {
        let row = self.row(y);
        let mut from = x % 64;
        for (n, word) in row.iter().enumerate().skip(x / 64) {
            let left = (if value { *word } else { !*word }) >> from << from;
            if left != 0 {
                return (n * 64 + left.trailing_zeros() as usize).min(self.width);
            }
            from = 0;
        }
        self.width
    }

    /// How many pixels are set.
    pub(super) fn count(&self) -> usize {
        let ones = |word: &u64| word.count_ones() as usize;
        self.words.par_iter().with_min_len(4096).map(ones).sum()
    }
}
