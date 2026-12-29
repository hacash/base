//! SHA3-256 and SHA-256 digest helpers.

use sha2::Sha256;
use sha3::{Digest, Sha3_256};

pub const HASH_SIZE: usize = 32;

/// SHA3-256 digest of any byte-like input.
pub fn calculate_hash(data: impl AsRef<[u8]>) -> [u8; HASH_SIZE] {
    let mut hasher = Sha3_256::new();
    hasher.update(data.as_ref());
    let out = hasher.finalize();
    let mut buf = [0u8; HASH_SIZE];
    buf.copy_from_slice(&out);
    buf
}

/// SHA-256 digest of any byte-like input.
pub fn sha2_256(data: impl AsRef<[u8]>) -> [u8; HASH_SIZE] {
    let out = Sha256::digest(data.as_ref());
    let mut buf = [0u8; HASH_SIZE];
    buf.copy_from_slice(&out);
    buf
}
