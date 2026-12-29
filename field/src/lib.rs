//! Binary and JSON codec traits and wire primitives.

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
mod reader;
mod types;

pub use codec::*;
pub use field_derive::BasicFieldCodec as FieldCodec;
pub use json::*;
pub use reader::Reader;
pub use types::*;

/// Wire decoder cursor that tracks the consumed byte count.
pub type Cursor<'a, C> = Reader<'a, C>;
