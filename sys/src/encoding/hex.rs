//! Hex encoding and strict-length decoding.

use crate::{codes, errc, Ret, ToHex};

/// Decode exactly `len` bytes from unprefixed hex.
pub fn bytes_from_hex(stuff: &[u8], len: usize) -> Ret<Vec<u8>> {
    decode_hex(stuff, len, || vec![0; len])
}

/// Decode unprefixed hex directly into a fixed-size array.
pub fn fixed_from_hex<const N: usize>(stuff: &[u8]) -> Ret<[u8; N]> {
    decode_hex(stuff, N, || [0; N])
}

// Validate before allocating the output, including for a caller-supplied length.
fn decode_hex<T: AsMut<[u8]>>(stuff: &[u8], len: usize, output: impl FnOnce() -> T) -> Ret<T> {
    let got = stuff.len();
    let expect = len * 2;
    if got != expect {
        return Err(errc(
            codes::INVALID_FORMAT,
            format!(
                "hex size invalid: expected {} chars but got {}",
                expect, got
            ),
        ));
    }
    let mut out = output();
    hex::decode_to_slice(stuff, out.as_mut())
        .map_err(|e| errc(codes::INVALID_FORMAT, e.to_string()))?;
    Ok(out)
}

impl ToHex for [u8] {
    fn to_hex(&self) -> String {
        hex::encode(self)
    }
}

impl<const N: usize> ToHex for [u8; N] {
    fn to_hex(&self) -> String {
        hex::encode(self)
    }
}
