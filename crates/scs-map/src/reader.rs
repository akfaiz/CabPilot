//! Bounds-checked little-endian reads at absolute offsets.

use crate::error::MapError;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub(crate) fn data_len(&self) -> usize {
        self.data.len()
    }

    /// An `i32` count at `at` that must not be negative, nor larger than the
    /// number of bytes in the file (no element is smaller than a byte).
    pub(crate) fn count_at(&self, at: usize) -> Result<usize, MapError> {
        let n = self.i32(at)?;
        usize::try_from(n)
            .ok()
            .filter(|n| *n <= self.data.len())
            .ok_or_else(|| MapError::Corrupt(format!("count {n} at {at} is impossible")))
    }

    fn bytes<const N: usize>(&self, at: usize) -> Result<[u8; N], MapError> {
        at.checked_add(N)
            .and_then(|end| self.data.get(at..end))
            .map(|b| <[u8; N]>::try_from(b).expect("slice has length N"))
            .ok_or(MapError::Truncated {
                at,
                needed: N,
                len: self.data.len(),
            })
    }

    pub(crate) fn u8(&self, at: usize) -> Result<u8, MapError> {
        Ok(self.bytes::<1>(at)?[0])
    }

    pub(crate) fn u16(&self, at: usize) -> Result<u16, MapError> {
        Ok(u16::from_le_bytes(self.bytes(at)?))
    }

    pub(crate) fn i32(&self, at: usize) -> Result<i32, MapError> {
        Ok(i32::from_le_bytes(self.bytes(at)?))
    }

    pub(crate) fn u32(&self, at: usize) -> Result<u32, MapError> {
        Ok(u32::from_le_bytes(self.bytes(at)?))
    }

    pub(crate) fn u64(&self, at: usize) -> Result<u64, MapError> {
        Ok(u64::from_le_bytes(self.bytes(at)?))
    }

    pub(crate) fn f32(&self, at: usize) -> Result<f32, MapError> {
        Ok(f32::from_le_bytes(self.bytes(at)?))
    }

    /// A count stored as `i32` at `at`: negative counts are corrupt, and a
    /// count whose elements (`size` bytes each, starting right after the
    /// count plus `skip` bytes) cannot fit in the rest of the file is
    /// corrupt too, so no loop or allocation is driven by a lie.
    pub(crate) fn count(&self, at: usize, skip: usize, size: usize) -> Result<usize, MapError> {
        let n = self.i32(at)?;
        let n = usize::try_from(n)
            .map_err(|_| MapError::Corrupt(format!("negative count {n} at {at}")))?;
        let start = at.saturating_add(4).saturating_add(skip);
        let need = n.checked_mul(size).and_then(|b| start.checked_add(b));
        match need {
            Some(end) if end <= self.data.len() => Ok(n),
            _ => Err(MapError::Corrupt(format!(
                "count {n} at {at} does not fit in the file ({} bytes)",
                self.data.len()
            ))),
        }
    }
}
