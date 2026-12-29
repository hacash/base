//! Parse and bound request parameters and count encoded response bytes.

use std::str::FromStr;

use crate::{Output, Params};
use serde_json::{json, Value};
use sys::{errf, Ret};

pub fn wire<'a>(q: &Query, body: &'a [u8]) -> Ret<std::borrow::Cow<'a, [u8]>> {
    match q.get("encoding").unwrap_or("raw") {
        "raw" => Ok(body.into()),
        "hex" => Ok(sys::bytes_from_hex(body, body.len() / 2)?.into()),
        _ => Err(errf!("expected raw or hex encoding")),
    }
}

pub struct Query(pub Params);
impl Query {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    pub fn required(&self, key: &str) -> Ret<&str> {
        self.get(key)
            .ok_or_else(|| sys::errc("invalid_parameter", format!("missing {key}")))
    }
    pub fn parse<T: FromStr>(&self, key: &str) -> Ret<Option<T>> {
        self.get(key)
            .map(|s| {
                s.parse()
                    .map_err(|_| sys::errc("invalid_parameter", format!("invalid {key}")))
            })
            .transpose()
    }
    pub fn flag(&self, key: &str) -> Ret<bool> {
        match self.get(key) {
            None | Some("0" | "false") => Ok(false),
            Some("1" | "true") => Ok(true),
            _ => Err(sys::errc("invalid_parameter", format!("invalid {key}"))),
        }
    }
    pub fn add_include(&mut self, key: &str) {
        if !self.include(key) {
            let fields = self.0.entry("include".into()).or_default();
            if !fields.is_empty() {
                fields.push(',')
            }
            fields.push_str(key);
        }
    }
    pub fn include(&self, key: &str) -> bool {
        self.get("include")
            .is_some_and(|s| s.split(',').any(|k| k == key))
    }
    pub fn limit(&self, default: usize) -> Ret<usize> {
        match self.parse("limit")?.unwrap_or(default) {
            0 => Err(errf!("limit must be positive")),
            n => Ok(n),
        }
    }
    pub fn order_desc(&self) -> Ret<bool> {
        match self.get("order").unwrap_or("asc") {
            "asc" => Ok(false),
            "desc" => Ok(true),
            _ => Err(errf!("invalid order")),
        }
    }
    /// Non-paginated projections honor an explicit budget or return an error.
    /// Existing callers that did not request a limit keep their complete response.
    pub fn bounded(&self, output: Output, max: usize) -> Ret<Output> {
        if self.get("size").is_none() {
            return Ok(output);
        }
        self.enforce_budget(output, max)
    }

    pub fn enforce_budget(&self, output: Output, max: usize) -> Ret<Output> {
        let size = self.size(max)?;
        if let Output::Json(mut v) = output {
            if v.get("ret").is_none() {
                v["ret"] = json!(0);
            }
            if encoded_len(&v) > size {
                return Err(sys::errc("response_too_large", "response exceeds size"));
            }
            return Ok(Output::Json(v));
        }
        Ok(output)
    }

    pub fn size(&self, max: usize) -> Ret<usize> {
        match self.parse::<usize>("size")? {
            Some(0) => Err(errf!("size must be positive")),
            s => Ok(s.unwrap_or(max).min(max)),
        }
    }
}

/// Encode integer rates without narrowing them to JSON consumer precision.
pub fn decimal<S: serde::Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

/// Count the exact compact encoding without allocating a temporary String.
pub fn encoded_len(v: &impl serde::Serialize) -> usize {
    #[derive(Default)]
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Count::default();
    serde_json::to_writer(&mut counter, v).expect("serializable response");
    counter.0
}

/// Compact JSON budget after fixed envelope costs. Only a non-terminal
/// cursor also needs room for a continuation marker in scan.resume.
#[derive(Clone, Copy)]
pub struct PageBudget {
    size: usize,
    continuation: usize,
}
impl From<usize> for PageBudget {
    fn from(size: usize) -> Self {
        Self {
            size,
            continuation: 0,
        }
    }
}
impl PageBudget {
    /// Reserve extra response bytes only when a continuation cursor is present.
    pub fn with_continuation(size: usize, continuation: usize) -> Self {
        Self { size, continuation }
    }

    fn fits(self, used: usize, next: &impl serde::Serialize) -> bool {
        let bytes = used + encoded_len(next);
        bytes <= self.size
            && (self.size - bytes >= self.continuation
                || serde_json::to_value(next).is_ok_and(|v| v.is_null()))
    }
}

pub struct Page<T = Value, Cursor = Value> {
    response: Value,
    items: Vec<T>,
    next: Option<Cursor>,
    used: usize,
    budget: PageBudget,
}
impl<T: serde::Serialize + Into<Value>, Cursor: serde::Serialize + Into<Value>> Page<T, Cursor> {
    pub fn with_response(response: Value, size: impl Into<PageBudget>) -> Self {
        debug_assert!(
            response["list"].as_array().is_some_and(Vec::is_empty)
                && response.get("next_cursor") == Some(&Value::Null)
        );
        let used = encoded_len(&response) - 4;
        Self {
            response,
            items: Vec::new(),
            next: None,
            used,
            budget: size.into(),
        }
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn push(&mut self, item: T, next: Cursor) -> Ret<bool> {
        let used = self.used + encoded_len(&item) + usize::from(!self.items.is_empty());
        if !self.budget.fits(used, &next) {
            if self.items.is_empty() {
                return Err(errf!("size too small for one item"));
            }
            return Ok(false);
        }
        self.used = used;
        self.items.push(item);
        self.next = Some(next);
        Ok(true)
    }
    pub fn finish_at(mut self, next: Cursor) -> Ret<Output> {
        if self.budget.fits(self.used, &next) {
            self.next = Some(next);
        } else if self.items.is_empty() {
            return Err(errf!("size too small"));
        }
        self.finish()
    }

    pub fn finish(mut self) -> Ret<Output> {
        if self.next.is_none() && self.used + 4 > self.budget.size {
            return Err(errf!("size too small"));
        }
        self.response["list"] = Value::Array(self.items.into_iter().map(Into::into).collect());
        self.response["next_cursor"] = self.next.map(Into::into).unwrap_or(Value::Null);
        Ok(Output::Json(self.response))
    }
}
