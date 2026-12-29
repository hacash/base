//! Scan JSON, validate nested values and borrow the outer elements.

use sys::Ret;

/// Maximum nesting inside the root collection. The root itself is excluded.
const MAX_DEPTH: i32 = 128;

use super::strings::validate_string;

/// Strict JSON number grammar `-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?`
fn validate_number(s: &str) -> Ret<()> {
    let mut chars = s.chars().peekable();
    if chars.peek() == Some(&'-') {
        chars.next();
    }
    match chars.next() {
        Some('0') => {
            if matches!(chars.peek(), Some('0'..='9')) {
                return errf!("json number has leading zeros");
            }
        }
        Some('1'..='9') => {
            while matches!(chars.peek(), Some('0'..='9')) {
                chars.next();
            }
        }
        _ => return errf!("json number is invalid"),
    }
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut frac_digits = 0;
        while matches!(chars.peek(), Some('0'..='9')) {
            chars.next();
            frac_digits += 1;
        }
        if frac_digits == 0 {
            return errf!("json number fraction is incomplete");
        }
    }
    if matches!(chars.peek(), Some('e') | Some('E')) {
        chars.next();
        if matches!(chars.peek(), Some('+') | Some('-')) {
            chars.next();
        }
        let mut exp_digits = 0;
        while matches!(chars.peek(), Some('0'..='9')) {
            chars.next();
            exp_digits += 1;
        }
        if exp_digits == 0 {
            return errf!("json number exponent is incomplete");
        }
    }
    if chars.peek().is_some() {
        return errf!("json number has trailing characters");
    }
    Ok(())
}

fn expect_literal(s: &str, lit: &str) -> Ret<()> {
    if s == lit {
        Ok(())
    } else {
        errf!("json literal is invalid")
    }
}

/// Validate that `s` is exactly one complete JSON value, recursion bounded by the
/// `MAX_DEPTH` check inside `visit_items`. Nested objects use lenient keys; top-level keys stay unescaped.
fn validate_value(s: &str) -> Ret<()> {
    let s = s.trim();
    let Some(c) = s.chars().next() else {
        return errf!("json value is empty");
    };
    match c {
        '"' => validate_string(s),
        '{' => visit_items(s, '{', '}', |pair| parse_member(pair, false).map(|_| ())),
        '[' => visit_items(s, '[', ']', validate_value),
        't' => expect_literal(s, "true"),
        'f' => expect_literal(s, "false"),
        'n' => expect_literal(s, "null"),
        '-' | '0'..='9' => validate_number(s),
        _ => errf!("json value is invalid"),
    }
}

/// Visit raw members internally. Nested collections only need validation.
/// External callbacks run after the full document has been parsed.
fn visit_items<'a>(
    s: &'a str,
    start_char: char,
    end_char: char,
    mut visit: impl FnMut(&'a str) -> Ret<()>,
) -> Ret<()> {
    let s = s.trim();
    if !s.starts_with(start_char) || !s.ends_with(end_char) {
        return errf!(
            "json root must be wrapped by '{}' and '{}'",
            start_char,
            end_char
        );
    }
    let content = &s[1..s.len() - 1];
    // Preserve the split-then-validate error order. Structural errors in this
    // collection take priority over errors in any of its members.
    let mut result = Ok(());
    let mut depth = 0i32;
    let mut last = 0usize;
    let mut saw_top_comma = false;
    let mut in_quote = false;
    let mut escaped = false;
    for (i, c) in content.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_quote = false;
            }
            continue;
        }
        match c {
            '"' => in_quote = true,
            '{' | '[' => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return errf!("json nesting is too deep");
                }
            }
            '}' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return errf!("json brackets are unbalanced");
                }
            }
            ',' if depth == 0 => {
                let item = content[last..i].trim();
                if item.is_empty() {
                    return errf!("json has an empty item");
                }
                if result.is_ok() {
                    result = visit(item);
                }
                last = i + 1;
                saw_top_comma = true;
            }
            _ => {}
        }
    }
    if in_quote {
        return errf!("json string is not closed");
    }
    if depth != 0 {
        return errf!("json brackets are unbalanced");
    }
    let tail = content[last..].trim();
    if !tail.is_empty() {
        result?;
        return visit(tail);
    } else if saw_top_comma {
        return errf!("json has a trailing comma");
    }
    result
}

pub fn split_array(s: &str) -> Ret<Vec<&str>> {
    let mut out = Vec::new();
    visit_items(s, '[', ']', |item| {
        validate_value(item)?;
        out.push(item);
        Ok(())
    })?;
    Ok(out)
}

pub fn split_object(s: &str) -> Ret<Vec<(&str, &str)>> {
    let mut out = Vec::new();
    visit_items(s, '{', '}', |pair| {
        out.push(parse_member(pair, true)?);
        Ok(())
    })?;
    Ok(out)
}

/// Root keys are borrowed verbatim. Nested keys may contain escapes.
fn parse_member(pair: &str, strict_keys: bool) -> Ret<(&str, &str)> {
    let mut in_quote = false;
    let mut escaped = false;
    let mut colon = None;
    for (i, c) in pair.char_indices() {
        if in_quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_quote = false;
            }
            continue;
        }
        if c == '"' {
            in_quote = true;
        } else if c == ':' {
            colon = Some(i);
            break;
        }
    }
    let Some(i) = colon else {
        return errf!("json object member is missing ':'");
    };
    let key_raw = pair[..i].trim();
    if !(key_raw.starts_with('"') && key_raw.ends_with('"') && key_raw.len() >= 2) {
        return errf!("json object key must be a quoted string");
    }
    if strict_keys {
        if key_raw.contains('\\') {
            return errf!("json object key must not be escaped");
        }
    } else {
        validate_string(key_raw)?;
    }
    let value = pair[i + 1..].trim();
    validate_value(value)?;
    Ok((super::json_unquote(key_raw), value))
}
