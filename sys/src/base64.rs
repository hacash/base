//! Base64 helpers (standard alphabet) for binary JSON output.

use base64::prelude::*;

pub trait ToBase64 {
    fn to_base64(&self) -> String;
}

impl ToBase64 for [u8] {
    fn to_base64(&self) -> String {
        BASE64_STANDARD.encode(self)
    }
}

impl<const N: usize> ToBase64 for [u8; N] {
    fn to_base64(&self) -> String {
        BASE64_STANDARD.encode(self)
    }
}

pub fn to_readable_or_base64(s: &[u8]) -> String {
    match crate::bytes_try_to_readable_string(s) {
        Some(s) => s,
        None => BASE64_STANDARD.encode(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_standard_alphabet() {
        assert_eq!(b"hello".to_base64(), "aGVsbG8=");
        assert_eq!([0u8; 3].to_base64(), "AAAA");
        assert_eq!(to_readable_or_base64(b"ok"), "ok");
        assert_eq!(to_readable_or_base64(&[0xff, 0x00]), "/wA=");
    }
}
