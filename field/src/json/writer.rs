use super::{strings::json_escape_into, JSONFormater};
use crate::ToJSON;

/// Incremental JSON object writer for the `to_json(&self, out: &mut Json)`
/// seam (spec §4.1/§10): wraps the output [`JSONFormater`] with the text
/// buffer, so action `to_json` impls append `"key":value` fields in
/// declaration order while sharing the caller's binary/unit/diamond-list
/// format choices. Strict output: one shape per format selection.
///
/// `Json::new()` opens the object; `field`/`raw_field`/`object_field` append
/// comma-separated members; `finish` closes it exactly once; `to_string`
/// yields the text. Field keys are emitted with serde-compatible escaping.
pub struct Json {
    fmt: JSONFormater,
    buf: String,
    closed: bool,
}

impl Default for Json {
    fn default() -> Self {
        Self::new()
    }
}

impl Json {
    /// New writer with the default formatter and an opened object.
    pub fn new() -> Self {
        Self {
            fmt: JSONFormater::default(),
            buf: "{".to_owned(),
            closed: false,
        }
    }

    /// New writer carrying `fmt` (binary format, amount unit, diamond CSV).
    pub fn with_formater(fmt: JSONFormater) -> Self {
        Self {
            fmt,
            buf: "{".to_owned(),
            closed: false,
        }
    }

    /// Output format shared by every field written afterwards.
    pub fn formater(&self) -> &JSONFormater {
        &self.fmt
    }

    /// Mutable format override (set before writing fields).
    pub fn formater_mut(&mut self) -> &mut JSONFormater {
        &mut self.fmt
    }

    /// Append `"key":<to_json_fmt>`.
    pub fn field<T: ToJSON + ?Sized>(&mut self, key: &str, value: &T) -> &mut Self {
        self.key_sep(key);
        self.buf.push_str(&value.to_json_fmt(&self.fmt));
        self
    }

    /// Append `"key":<raw>` where `raw` is already a complete JSON value
    /// (arrays and objects composed through their own `Json` buffers).
    pub fn raw_field(&mut self, key: &str, raw: &str) -> &mut Self {
        self.key_sep(key);
        self.buf.push_str(raw);
        self
    }

    /// Append `"key":{...}` built by `f` in a child writer sharing this
    /// writer's formatter (nested action objects, spec §4.3 containers).
    pub fn object_field(&mut self, key: &str, f: impl FnOnce(&mut Json)) -> &mut Self {
        let mut child = Json::with_formater(self.fmt.clone());
        f(&mut child);
        child.finish();
        let text = child.buf;
        self.raw_field(key, &text)
    }

    fn key_sep(&mut self, key: &str) {
        let content = &self.buf[1..];
        if !content.is_empty() && !self.closed {
            self.buf.push(',');
        }
        self.buf.push('"');
        json_escape_into(key, &mut self.buf);
        self.buf.push_str("\":");
    }

    /// Close the object exactly once (drops the trailing comma if any).
    /// Idempotent; later writes after `finish` are caller bugs.
    pub fn finish(&mut self) -> &mut Self {
        if self.closed {
            return self;
        }
        if self.buf.ends_with(',') {
            self.buf.pop();
        }
        self.buf.push('}');
        self.closed = true;
        self
    }

    /// Whether any field was written.
    pub fn is_empty(&self) -> bool {
        self.buf.len() == 1
    }

    /// The written text; call after [`Json::finish`] for the complete object.
    #[allow(clippy::inherent_to_string)] // Keep the public snapshot method callable before finish.
    pub fn to_string(&self) -> String {
        self.buf.clone()
    }

    /// Consuming variant of [`Json::to_string`].
    pub fn into_string(mut self) -> String {
        self.finish();
        self.buf
    }
}
