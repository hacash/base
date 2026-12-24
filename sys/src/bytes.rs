//! `Bytes` — `Arc<Vec<u8>>` + `[start..end)` range, cheap clone / slice. The
//! fundamental buffer type across all crates for state values, block data, KV
//! storage (spec §3 moves this `Bytes` shape into the new `sys`).
//!
//! The former `Vec<u8>` alias lives on as [`crate::RawBytes`].

use std::sync::Arc;

/// The skeleton's plain byte-vector alias, renamed per spec §3 so `Bytes` can
/// take its old meaning (shared buffer + range). Nothing inside `sys` uses it
/// yet; downstream crates keep their `Vec<u8>` surfaces under this name until
/// their batches adopt the range type.
#[allow(dead_code)]
pub type RawBytes = Vec<u8>;

#[derive(Clone, Debug)]
pub struct Bytes {
    data: Arc<Vec<u8>>,
    start: usize,
    end: usize,
}

impl Bytes {
    pub fn from_vec(v: Vec<u8>) -> Self {
        let end = v.len();
        Self {
            data: Arc::new(v),
            start: 0,
            end,
        }
    }

    pub fn from_slice(s: &[u8]) -> Self {
        Self::from_vec(s.to_vec())
    }

    pub fn from_arc_vec_slice(data: Arc<Vec<u8>>, start: usize, len: usize) -> Self {
        let end = start + len;
        assert!(
            start <= end && end <= data.len(),
            "Bytes::from_arc_vec_slice out of bounds"
        );
        Self { data, start, end }
    }

    pub fn slice(&self, start: usize, len: usize) -> Self {
        let abs_start = self.start + start;
        let abs_end = abs_start + len;
        assert!(
            abs_start <= abs_end && abs_end <= self.end,
            "Bytes::slice out of bounds"
        );
        Self {
            data: self.data.clone(),
            start: abs_start,
            end: abs_end,
        }
    }

    pub fn len(&self) -> usize {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Keep only the visible bytes when retaining this buffer long term.
    /// A full-buffer range keeps its existing allocation, including when shared.
    pub fn into_compact(self) -> Self {
        if self.start == 0 && self.end == self.data.len() {
            return self;
        }
        Self::from_slice(self.as_ref())
    }

    pub fn into_vec(self) -> Vec<u8> {
        let Self { data, start, end } = self;
        if start == 0 && end == data.len() {
            return Arc::try_unwrap(data).unwrap_or_else(|data| data.as_ref().clone());
        }
        data[start..end].to_vec()
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.data[self.start..self.end]
    }
}

impl std::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.data, &other.data)
            && self.start == other.start
            && self.end == other.end
        {
            return true;
        }
        self.as_ref() == other.as_ref()
    }
}
impl Eq for Bytes {}

impl PartialOrd for Bytes {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Bytes {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_ref().cmp(other.as_ref())
    }
}

impl std::hash::Hash for Bytes {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_ref().hash(state)
    }
}

impl std::borrow::Borrow<[u8]> for Bytes {
    fn borrow(&self) -> &[u8] {
        self.as_ref()
    }
}

// ============================================================
// Byte-slice parsing helpers
// ============================================================

/// Parse first 8 bytes of `b` as big-endian u64.
/// Panics if `b.len() < 8` — a short value means data corruption.
#[inline]
pub fn parse_u64_be(b: &[u8]) -> u64 {
    let bytes: &[u8; 8] = b[..8]
        .try_into()
        .unwrap_or_else(|_| panic!("parse_u64_be: expected 8 bytes, got {}", b.len()));
    u64::from_be_bytes(*bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_and_into_vec() {
        let b = Bytes::from_vec(vec![1, 2, 3, 4, 5]);
        assert_eq!(b.len(), 5);
        let s = b.slice(1, 3);
        assert_eq!(s.as_ref(), &[2, 3, 4]);
        assert_eq!(s.into_vec(), vec![2, 3, 4]);
        // full-range into_vec consumes the Arc without copying
        let whole = Bytes::from_vec(vec![9, 8]).into_vec();
        assert_eq!(whole, vec![9, 8]);
    }

    #[test]
    fn content_equality_regardless_of_range() {
        let a = Bytes::from_vec(vec![1, 2, 3]);
        let b = Bytes::from_vec(vec![0, 1, 2, 3]).slice(1, 3);
        assert_eq!(a, b);
        assert_ne!(a, Bytes::from_vec(vec![1, 2, 4]));
    }

    #[test]
    fn compact_keeps_whole_buffers_and_detaches_subranges() {
        let whole = Bytes::from_vec(vec![1, 2, 3, 4, 5]);
        let retained = whole.clone().into_compact();
        assert!(Arc::ptr_eq(&whole.data, &retained.data));

        let subrange = whole.slice(1, 3);
        let compact = subrange.clone().into_compact();
        assert_eq!(compact, subrange);
        assert!(!Arc::ptr_eq(&whole.data, &compact.data));
        assert_eq!((compact.start, compact.end, compact.data.len()), (0, 3, 3));

        let empty = whole.slice(2, 0).into_compact();
        assert!(empty.is_empty());
        assert!(!Arc::ptr_eq(&whole.data, &empty.data));
        assert!(empty.data.is_empty());
    }

    #[test]
    fn parse_u64_be_reads_big_endian() {
        assert_eq!(parse_u64_be(&[0, 0, 0, 0, 0, 0, 1, 0]), 256);
    }
}
