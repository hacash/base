//! Binary and JSON codec traits and wire primitives.
//!
//! ```
//! extern crate hacash_field as field;
//!
//! use field::{Decode, Encode, FieldCodec, FromJSON, ToJSON, Uint2};
//!
//! #[derive(Clone, FieldCodec)]
//! #[field_codec(schema = false)]
//! struct Record {
//!     count: Uint2,
//! }
//!
//! let mut record = Record::default();
//! record.from_json(r#"{"count":42}"#).unwrap();
//! assert_eq!(record.encode(), [0, 42]);
//! let (decoded, used) = Record::decode(&record.encode()).unwrap();
//! assert_eq!(used, 2);
//! assert_eq!(decoded.to_json(), r#"{"count":42}"#);
//! ```

#![forbid(unsafe_code)]

macro_rules! normalf {
    ($($arg:tt)*) => {
        Err(sys::errc(sys::codes::INVALID_FORMAT, format!($($arg)*)))
    };
}

macro_rules! errf {
    ($($arg:tt)*) => {
        Err(sys::Error::fault(format!($($arg)*)))
    };
}

mod codec;
mod json;
mod types;

pub use codec::*;
pub use field_derive::FieldCodec;
pub use json::*;
pub use types::*;

/// Wire decoder cursor that tracks the consumed byte count.
pub type Cursor<'a> = Reader<'a>;
