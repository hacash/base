//! Quote and unescape JSON strings, validate surrogate pairs and recognize integer text.

use std::borrow::Cow;
use sys::Ret;

pub fn json_unquote(s: &str) -> &str {
    let s = s.trim();
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

pub(super) fn json_escape_into(s: &str, encoded: &mut String) {
    for ch in s.chars() {
        match ch {
            '"' => encoded.push_str("\\\""),
            '\\' => encoded.push_str("\\\\"),
            '\u{08}' => encoded.push_str("\\b"),
            '\u{0C}' => encoded.push_str("\\f"),
            '\n' => encoded.push_str("\\n"),
            '\r' => encoded.push_str("\\r"),
            '\t' => encoded.push_str("\\t"),
            c if c <= '\u{1F}' => {
                use std::fmt::Write;
                let _ = write!(encoded, "\\u{:04x}", c as u32);
            }
            c => encoded.push(c),
        }
    }
}

/// Escape `s` as JSON string content (no surrounding quotes).
/// SDK `esc` uses this; `q()` then adds quotes.
pub fn json_escape_raw(s: &str) -> String {
    let mut encoded = String::with_capacity(s.len());
    json_escape_into(s, &mut encoded);
    encoded
}

/// Escape `s` as a JSON string literal, matching serde_json's default output
/// (includes the surrounding quotes). Mint's API and the VM sandbox API
/// delegate here.
pub fn json_escape(s: &str) -> String {
    let mut encoded = String::with_capacity(s.len() + 2);
    encoded.push('"');
    json_escape_into(s, &mut encoded);
    encoded.push('"');
    encoded
}

pub fn json_expect_quoted(s: &str) -> Ret<&str> {
    let s = s.trim();
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        return Ok(&s[1..s.len() - 1]);
    }
    errf!("json string must be quoted")
}

pub fn json_expect_unquoted(s: &str) -> Ret<&str> {
    let s = s.trim();
    if s.starts_with('"') || s.ends_with('"') {
        return errf!("json value must not be quoted");
    }
    Ok(s)
}

/// Return an unsigned base-10 integer from either a JSON number or string.
/// Quoted values are decoded as JSON strings first, preserving integers that
/// cannot be represented exactly by JavaScript's `Number` type.
pub fn json_expect_uint_text(s: &str) -> Ret<Cow<'_, str>> {
    let s = s.trim();
    let (text, quoted) = if s.starts_with('"') {
        (Cow::Owned(json_expect_quoted_decoded(s)?), true)
    } else {
        (Cow::Borrowed(json_expect_unquoted(s)?), false)
    };
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return errf!("json value must be an unsigned decimal integer");
    }
    // A string is decimal text and may contain leading zeroes. An unquoted
    // value must also obey the JSON number grammar.
    if !quoted && bytes.len() > 1 && bytes[0] == b'0' {
        return errf!("json number has leading zeros");
    }
    Ok(text)
}

/// Decode a quoted JSON string (escapes + surrogate pairs), returning the
/// decoded content.
pub fn json_expect_quoted_decoded(s: &str) -> Ret<String> {
    Ok(quoted_text(s)?.into_owned())
}

/// Borrow plain content. The decoder handles escapes and reports malformed
/// strings with the same diagnostics as the owned entry point.
pub(super) fn quoted_text(s: &str) -> Ret<Cow<'_, str>> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        if !inner.bytes().any(|b| matches!(b, 0..=31 | b'"' | b'\\')) {
            return Ok(Cow::Borrowed(inner));
        }
    }
    quoted_decoded(s).map(Cow::Owned)
}

/// Handwritten JSON string unescaping (no serde_json dependency):
/// \" \\ \/ \b \f \n \r \t \uXXXX (incl. surrogate pairs); input must be exactly one quoted string, closing quote must end it.
pub(super) fn quoted_decoded(s: &str) -> Ret<String> {
    let s = s.trim();
    if !s.starts_with('"') {
        return errf!("json string must be quoted");
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s[1..].chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            // An unescaped quote is the closing quote: it must end the input.
            if chars.as_str().trim().is_empty() {
                return Ok(out);
            }
            return errf!("json string has trailing characters after closing quote");
        }
        if c != '\\' {
            // Consistent with serde_json: unescaped control characters are invalid
            if (c as u32) < 0x20 {
                return errf!("json string has unescaped control character");
            }
            out.push(c);
            continue;
        }
        let Some(esc) = chars.next() else {
            return errf!("json string ends with incomplete escape");
        };
        match esc {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let code = json_hex4(&mut chars)?;
                if (0xD800..0xDC00).contains(&code) {
                    // A high surrogate must be immediately followed by a \uXXXX low surrogate
                    // (serde_json-compatible — Python's ensure_ascii emits surrogate pairs).
                    if chars.next() != Some('\\') || chars.next() != Some('u') {
                        return errf!(
                            "json \\u high surrogate must be followed by a low surrogate"
                        );
                    }
                    let low = json_hex4(&mut chars)?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return errf!("json \\u surrogate pair is invalid");
                    }
                    let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                    let ch = char::from_u32(combined).ok_or_else(|| {
                        sys::errc(
                            sys::codes::INVALID_FORMAT,
                            format!("json \\u escape invalid: \\u{code:x}"),
                        )
                    })?;
                    out.push(ch);
                } else if (0xDC00..0xE000).contains(&code) {
                    return errf!("json \\u low surrogate without a high surrogate");
                } else {
                    let ch = char::from_u32(code).ok_or_else(|| {
                        sys::errc(
                            sys::codes::INVALID_FORMAT,
                            format!("json \\u escape invalid: \\u{code:x}"),
                        )
                    })?;
                    out.push(ch);
                }
            }
            _ => return errf!("json string has invalid escape \\{}", esc),
        }
    }
    errf!("json string is not closed")
}

/// Read a 4-hex-digit escape (the XXXX part of `\uXXXX`).
fn json_hex4(chars: &mut std::str::Chars) -> Ret<u32> {
    let mut hex = String::with_capacity(4);
    for _ in 0..4 {
        let Some(h) = chars.next() else {
            return errf!("json \\u escape is truncated");
        };
        hex.push(h);
    }
    u32::from_str_radix(&hex, 16).map_err(|_| {
        sys::errc(
            sys::codes::INVALID_FORMAT,
            format!("json \\u escape invalid: \\u{hex}"),
        )
    })
}

/// Validate that `s` is exactly one quoted string (escape syntax checked
/// by `quoted_decoded`, which also validates surrogate pairs).
pub(super) fn validate_string(s: &str) -> Ret<()> {
    let mut has_escape = false;
    let mut escaped = false;
    let mut end = None;
    for (i, c) in s.char_indices().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            has_escape = true;
            escaped = true;
            continue;
        }
        if c == '"' {
            end = Some(i);
            break;
        }
        if (c as u32) < 0x20 {
            return errf!("json string has unescaped control character");
        }
    }
    let Some(end) = end else {
        return errf!("json string is not closed");
    };
    // The scan already checked the closing quote and control characters.
    // Only escapes require additional validation, including surrogate pairs.
    if has_escape {
        quoted_decoded(&s[..=end])?;
    }
    if !s[end + 1..].trim().is_empty() {
        return errf!("json string has trailing characters after closing quote");
    }
    Ok(())
}
