//! Text encodings implemented for both slices and fixed-size byte arrays.

/// Lowercase hexadecimal representation of the bytes.
pub trait ToHex {
    fn to_hex(&self) -> String;
}

/// Base64 using the standard alphabet.
pub trait ToBase64 {
    fn to_base64(&self) -> String;
}

mod ascii;
mod base64;
mod hex;
pub use ascii::*;
pub use base64::*;
pub use hex::*;
