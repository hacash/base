//! Decode a field, split a collection into borrowed items, or read a tagged byte string.

use super::{parser, strings::quoted_text};
use crate::FromJSON;
use sys::Ret;

/// Construct a JSON value through the field's existing mutable decoder.
/// Keeps object decoders transactional: parse fields into temporaries, assign only after all succeed.
pub fn json_decode_value<T: Default + FromJSON<C>, C>(json: &str, ctx: C) -> Ret<T> {
    let mut value = T::default();
    value.from_json(json, ctx)?;
    Ok(value)
}

/// Split a JSON array, returning raw slices of its top-level elements.
pub fn json_split_array(s: &str) -> Ret<Vec<&str>> {
    parser::split_array(s)
}

/// Split a JSON object, returning (key, raw value slice) pairs in document
/// order, keeping duplicate keys.
pub fn json_split_object(s: &str) -> Ret<Vec<(&str, &str)>> {
    parser::split_object(s)
}

pub fn json_decode_array(s: &str) -> Ret<(Vec<String>, usize)> {
    let items = json_split_array(s)?
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let n = items.len();
    Ok((items, n))
}

pub fn json_decode_binary(s: &str) -> Ret<Vec<u8>> {
    let raw = quoted_text(s)?;
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        let mut bytes = vec![0; hex.len() / 2];
        hex::decode_to_slice(hex, &mut bytes)
            .map_err(|e| sys::errc(sys::codes::INVALID_FORMAT, e.to_string()))?;
        return Ok(bytes);
    }
    if let Some(b64) = trimmed
        .strip_prefix("b64:")
        .or_else(|| trimmed.strip_prefix("B64:"))
    {
        use base64::prelude::*;
        return BASE64_STANDARD
            .decode(b64)
            .map_err(|e| sys::errc(sys::codes::INVALID_FORMAT, e.to_string()));
    }
    Ok(raw.into_owned().into_bytes())
}
