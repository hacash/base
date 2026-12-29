//! JSON format options and helpers used by generated and handwritten codecs.
//! The parser borrows input slices. Only tests depend on serde_json.

// Parse and emit JSON text.
mod decode;
mod object;
mod parser;
mod strings;
mod writer;
pub use decode::*;
pub use object::*;
pub use strings::*;
pub use writer::Json;

// Field implementations use the shared format options below.
mod binary;
mod lists;
mod scalars;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JSONBinaryFormat {
    Hex,
    Base64,
}

#[derive(Clone, Debug)]
pub struct JSONFormater {
    pub binary: JSONBinaryFormat,
    pub unit: String,
    /// Diamond-name lists serialize as a comma-joined CSV string (`A,B,C`);
    /// `false` emits the bare concatenation (`ABC`). `FromJSON` accepts both
    /// forms regardless of this option.
    pub diamond_list_csv: bool,
}

impl Default for JSONFormater {
    fn default() -> Self {
        Self {
            binary: JSONBinaryFormat::Hex,
            unit: String::new(),
            diamond_list_csv: true,
        }
    }
}

impl JSONFormater {
    pub fn new_unit(unit: &str) -> Self {
        Self {
            binary: JSONBinaryFormat::Hex,
            unit: unit.to_owned(),
            diamond_list_csv: true,
        }
    }
}
