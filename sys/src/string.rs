//! Readable-string (printable ASCII) helpers shared with the field crate's
//! JSON formatting and description rendering.

use crate::{codes, errc, Ret};

pub fn start_with_char(s: &str, c: char) -> bool {
    !s.is_empty() && s.as_bytes()[0] == c as u8
}

pub fn bytes_to_readable_string(bts: &[u8]) -> String {
    let mut s = String::with_capacity(bts.len());
    for &b in bts {
        s.push(if (32..=126).contains(&b) {
            b as char
        } else {
            ' '
        });
    }
    s.trim_end().to_owned()
}

pub fn bytes_from_readable_string(stuff: &[u8], len: usize) -> Ret<Vec<u8>> {
    if stuff.len() != len {
        return Err(errc(
            codes::INVALID_FORMAT,
            format!(
                "readable string length mismatch: expected {} but got {}",
                len,
                stuff.len()
            ),
        ));
    }
    let mut bts = vec![b' '; len];
    for (dst, &src) in bts.iter_mut().zip(stuff.iter()) {
        *dst = if (32..=126).contains(&src) { src } else { b' ' };
    }
    Ok(bts)
}

pub fn bytes_try_to_readable_string(bts: &[u8]) -> Option<String> {
    if !check_readable_string(bts) {
        return None;
    }
    Some(std::str::from_utf8(bts).ok()?.to_owned())
}

pub fn bytes_to_readable_string_or_hex(bts: &[u8]) -> String {
    match bytes_try_to_readable_string(bts) {
        Some(s) => s,
        None => hex::encode(bts),
    }
}

pub fn check_readable_string(bts: &[u8]) -> bool {
    bts.iter().all(|a| (32..=126).contains(a))
}

pub fn left_readable_string(bts: &[u8]) -> String {
    let end = bts
        .iter()
        .position(|a| !(32..=126).contains(a))
        .unwrap_or(bts.len());
    std::str::from_utf8(&bts[..end])
        .ok()
        .unwrap_or("")
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_string_helpers() {
        assert!(check_readable_string(b"hello"));
        assert!(!check_readable_string(&[0x7f]));
        assert_eq!(bytes_to_readable_string(b"hi\x00"), "hi");
        assert_eq!(
            bytes_from_readable_string(b"hi\x00", 3).unwrap(),
            b"hi ".to_vec()
        );
        assert!(bytes_from_readable_string(b"hi", 3).is_err());
        assert_eq!(bytes_to_readable_string_or_hex(&[0x00]), "00");
        assert_eq!(bytes_to_readable_string_or_hex(b"ok"), "ok");
        assert_eq!(left_readable_string(b"abc\x00def"), "abc");
        assert!(start_with_char("hello", 'h'));
        assert!(!start_with_char("", 'h'));
    }
}
