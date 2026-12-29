//! Read object members while checking duplicate keys and allowed field names.

use super::json_split_object;
use std::collections::HashMap;
use sys::Ret;

/// Name of the unknown-key error category. The helper returns a plain fault
/// with the context and key in its message. The SDK maps it to its own code.
pub const JSON_UNKNOWN_FIELD: &str = "unknown_field";

/// Visit a JSON object under the canonical codec rules: each key is
/// checked for duplication and membership before its value is visited.
/// The visitor is `dyn` rather than generic so the walk framework is compiled
/// once instead of once per decoder call site (wasm size); object field lists
/// are short, so duplicate detection scans the preceding pairs in place.
pub fn json_object_fields<'a>(
    json: &'a str,
    allowed: &[&str],
    visit: &mut dyn FnMut(&'a str, &'a str) -> Ret<()>,
) -> Ret<()> {
    let pairs = json_split_object(json)?;
    for (index, &(key, value)) in pairs.iter().enumerate() {
        reject_duplicate_key(&pairs[..index], key, "JSON")?;
        if !allowed.contains(&key) {
            return errf!("JSON field {} is unknown", key);
        }
        visit(key, value)?;
    }
    Ok(())
}

fn reject_duplicate_key(previous: &[(&str, &str)], key: &str, context: &str) -> Ret<()> {
    if previous.iter().any(|(k, _)| *k == key) {
        return errf!("{context} field {key} is duplicated");
    }
    Ok(())
}

fn json_reject_duplicate_keys<'a>(
    pairs: Vec<(&'a str, &'a str)>,
    context: &str,
) -> Ret<Vec<(&'a str, &'a str)>> {
    for (index, &(key, _)) in pairs.iter().enumerate() {
        reject_duplicate_key(&pairs[..index], key, context)?;
    }
    Ok(pairs)
}

/// Split a JSON object while enforcing the codec-wide duplicate-key rule.
/// Dynamic counterpart to [`json_object_fields`] for second-stage registry decoders (no allow-list).
pub fn json_object_entries(json: &str) -> Ret<Vec<(&str, &str)>> {
    json_reject_duplicate_keys(json_split_object(json)?, "JSON")
}

/// Split a JSON object and reject duplicate keys, with `context`-prefixed
/// messages (`"{context} is not a JSON object: …"` / `"{context} field K is duplicated"`).
pub fn json_object_pairs<'a>(json: &'a str, context: &str) -> Ret<Vec<(&'a str, &'a str)>> {
    let pairs = json_split_object(json)
        .map_err(|e| sys::Error::fault(format!("{context} is not a JSON object: {e}")))?;
    json_reject_duplicate_keys(pairs, context)
}

/// Reject keys outside `allowed`. Failure message is
/// `"{context} field {key} is unknown"` (the [`JSON_UNKNOWN_FIELD`] class).
pub fn json_reject_unknown(pairs: &[(&str, &str)], allowed: &[&str], context: &str) -> Ret<()> {
    for (key, _) in pairs {
        if !allowed.contains(key) {
            return Err(sys::Error::fault(format!(
                "{context} field {key} is unknown"
            )));
        }
    }
    Ok(())
}

/// Decode an object into an owned map after applying the canonical duplicate key rule.
/// Use [`json_object_entries`] when field order or raw slices must be preserved.
pub fn json_decode_object(s: &str) -> Ret<HashMap<String, String>> {
    Ok(json_object_entries(s)?
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}
