//! Binary and JSON contracts shared by all field types.

use crate::JSONFormater;
use sys::Ret;

/// Size and encoding must describe the same byte sequence.
pub trait Encode {
    fn size(&self) -> usize;
    fn encode_to(&self, out: &mut Vec<u8>);
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.size());
        self.encode_to(&mut out);
        out
    }
}

/// Decode a prefix and report exactly how many bytes it occupied.
/// The owner of a format chooses its context. Independent fields can use
/// `()`. Composite fields pass the same context to each member. A reference
/// to a larger configuration is a valid copyable context.
pub trait Decode<C>: Sized {
    fn decode(buf: &[u8], ctx: C) -> Ret<(Self, usize)>;
    /// Check a manually constructed value under the same rules as decoding.
    fn validate(&self, ctx: C) -> Ret<()>;
}

/// Decode one value spanning the entire input. A decoder error propagates
/// directly. Only a length mismatch calls `mismatch(used, total)`.
pub fn decode_exact<T: Decode<C>, E: From<sys::Error>, C>(
    buf: &[u8],
    ctx: C,
    mismatch: impl FnOnce(usize, usize) -> E,
) -> Result<T, E> {
    let (value, used) = T::decode(buf, ctx)?;
    if used != buf.len() {
        return Err(mismatch(used, buf.len()));
    }
    Ok(value)
}

pub trait ToJSON {
    fn to_json(&self) -> String {
        self.to_json_fmt(&JSONFormater::default())
    }

    fn to_json_fmt(&self, fmt: &JSONFormater) -> String;
}

/// Populate an existing value from JSON.
#[allow(clippy::wrong_self_convention)]
pub trait FromJSON<C> {
    fn from_json(&mut self, json: &str, ctx: C) -> Ret<()>;
}
