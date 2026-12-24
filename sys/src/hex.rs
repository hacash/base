//! Hex helpers: strict-length decode used by the field crate, plus the
//! `ToHex` trait for byte strings.

use crate::{codes, errc, Ret};

pub fn bytes_from_hex(stuff: &[u8], len: usize) -> Ret<Vec<u8>> {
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
    hex::decode(stuff)
        .map(|b| b[..len].to_vec())
        .map_err(|e| errc(codes::INVALID_FORMAT, e.to_string()))
}

pub trait ToHex {
    fn to_hex(&self) -> String;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_from_hex_checks_length() {
        assert_eq!(bytes_from_hex(b"0a1b", 2).unwrap(), vec![0x0a, 0x1b]);
        let e = bytes_from_hex(b"0a1", 2).unwrap_err();
        assert_eq!(e.msg, "hex size invalid: expected 4 chars but got 3");
        let e = bytes_from_hex(b"zzzz", 2).unwrap_err();
        assert!(e.is(codes::INVALID_FORMAT));
    }

    #[test]
    fn to_hex_matches_hex_crate() {
        assert_eq!([0u8, 255].to_hex(), "00ff");
        assert_eq!([0xABu8; 3].to_hex(), "ababab");
    }
}
