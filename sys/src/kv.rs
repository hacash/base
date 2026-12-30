//! Ordered byte-key databases with snapshot reads and atomic batch writes.

use std::sync::Arc;

use crate::{Rerr, Ret};

/// Stable storage error classes shared with existing engine callers.
pub mod codes {
    /// Batch validation failed before any writes were applied.
    pub const COMMIT_REJECTED: &str = "engine_commit_rejected";
    /// The commit failed and the previous generation is still current.
    pub const COMMIT_FAILED: &str = "engine_commit_failed";
    /// The outcome is unknown. Reopen and reconcile before retrying.
    pub const COMMIT_UNCERTAIN: &str = "engine_commit_uncertain";
    /// Persistent data failed an integrity check.
    pub const STORAGE_CORRUPT: &str = "engine_storage_corrupt";
}

/// Exclusive upper bound for a byte prefix, or no limit for an empty
/// prefix or one consisting entirely of 0xff.
pub fn prefix_end(prefix: &[u8]) -> Option<Vec<u8>> {
    let i = prefix.iter().rposition(|&b| b != u8::MAX)?;
    let mut end = prefix[..=i].to_vec();
    end[i] += 1;
    Some(end)
}

/// An immutable view of one database generation. Prefix scans visit full
/// keys in ascending byte order and propagate any underlying read error.
pub trait DBRead: Send + Sync {
    fn get(&self, key: &[u8]) -> Ret<Option<Vec<u8>>>;
    fn scan_prefix(&self, prefix: &[u8], visit: &mut dyn FnMut(&[u8], &[u8])) -> Rerr;

    /// A reader may stop the scan immediately on cancellation or a failed sink.
    fn try_scan_prefix(&self, prefix: &[u8], visit: &mut dyn FnMut(&[u8], &[u8]) -> Rerr) -> Rerr {
        let mut result = Ok(());
        self.scan_prefix(prefix, &mut |key, value| {
            if result.is_ok() {
                result = visit(key, value)
            }
        })?;
        result
    }

    /// Inclusive first and last full keys of the matching range. Backends
    /// with two-way cursors can skip the intervening keys and all values.
    fn prefix_bounds(&self, prefix: &[u8]) -> Ret<Option<(Vec<u8>, Vec<u8>)>> {
        let mut bounds: Option<(Vec<u8>, Vec<u8>)> = None;
        self.try_scan_prefix(prefix, &mut |key, _| {
            if let Some((_, last)) = &mut bounds {
                last.clear();
                last.extend_from_slice(key);
            } else {
                bounds = Some((key.to_vec(), key.to_vec()));
            }
            Ok(())
        })?;
        Ok(bounds)
    }

    fn is_empty(&self) -> Ret<bool> {
        let mut empty = true;
        self.scan_prefix(&[], &mut |_, _| empty = false)?;
        Ok(empty)
    }
}

/// A put or delete in an atomic database batch.
pub struct DBWrite<'a> {
    pub key: &'a [u8],
    pub value: Option<&'a [u8]>,
}

/// An ordered key-value database with immutable snapshots and atomic batches.
/// Apply entries in order, with the last entry for each key taking effect.
/// The backend's configured durability determines whether a successful
/// write is flushed before it returns. A failed write may already have committed.
pub trait StateDB: Send + Sync {
    fn snapshot(&self) -> Ret<Arc<dyn DBRead>>;
    fn write_sync(&self, writes: &[DBWrite<'_>]) -> Rerr;

    /// Only backends that defer durable commits require an explicit barrier.
    fn flush_interval(&self) -> Option<std::time::Duration> {
        None
    }
    fn flush(&self) -> Rerr {
        Ok(())
    }

    fn get(&self, key: &[u8]) -> Ret<Option<Vec<u8>>> {
        self.snapshot()?.get(key)
    }
}
