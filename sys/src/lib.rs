#![forbid(unsafe_code)]

//! Shared error model, byte helpers and stable storage error classes.
//!
//! Execution uses one [`Error`]. `kind` is only `Revert` or `Fault`.
//! Engine halt for the old Abort class is [`Error::is_fatal`] (`code` 581 or
//! 582), not a third kind. `value` carries throw / require / rejected-return
//! payloads; there is no side channel beside the error.

mod bytes;
pub mod diagnostic;
pub mod display;
mod encoding;
mod error;
mod hash;
pub mod ini;
pub mod kv;
pub mod shutdown;

pub use bytes::*;
pub use encoding::*;
pub use error::{codes, err, errc, origin, storage_code, Error, ErrorKind, OriginClass, Rerr, Ret};
pub use hash::*;
