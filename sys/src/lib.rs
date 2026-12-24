#![forbid(unsafe_code)]

//! Shared error model, byte helpers and stable storage error classes.
//!
//! Execution uses one [`Error`]. `kind` is only `Revert` or `Fault`.
//! Engine halt for the old Abort class is [`Error::is_fatal`] (`code` 161 or
//! 162), not a third kind. `value` carries throw / require / rejected-return
//! payloads; there is no side channel beside the error.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

mod base64;
mod bytes;
pub mod display;
mod hash;
mod hex;
pub mod ini;
pub mod shutdown;
mod string;

pub use base64::*;
pub use bytes::*;
pub use hash::*;
pub use hex::*;
pub use string::*;

pub mod codes {
    /// Canonical state backend read failure. Read errors are errors, never a
    /// synthesized missing-key answer.
    pub const STORAGE_READ_FAILED: &str = "storage_read_failed";
    /// Trusted persisted bytes that fail protocol decode. Never used for
    /// network/API/user-input decode.
    pub const STATE_DECODE_FAILED: &str = "state_decode_failed";
    /// A lookup that legitimately has no answer.
    pub const NOT_FOUND: &str = "not_found";
    /// Wire format or user input failed to decode.
    pub const INVALID_FORMAT: &str = "invalid_format";
    /// A required parameter section is absent from the table. Missing sections
    /// fail; there is no fallback to any mainnet profile (D12).
    pub const MISSING_PARAM_SECTION: &str = "missing_param_section";
    /// A required registry entry (host row, exec kind, codec, catalog) is
    /// absent. Missing entries fail; no hardcoded fallback exists (D15/D11).
    pub const MISSING_REGISTRY_ENTRY: &str = "missing_registry_entry";
    /// Duplicate registration where only the first one may win.
    pub const ALREADY_REGISTERED: &str = "already_registered";
    /// The feature is not part of this skeleton build.
    pub const UNSUPPORTED: &str = "unsupported";
    /// Gas budget exhausted.
    pub const OUT_OF_GAS: &str = "out_of_gas";
    /// VM entry depth or frame limits violated.
    pub const ENTRY_LIMIT: &str = "entry_limit";
    /// Chain-level invariant broken (balance shortfall, fee mismatch...).
    pub const LEDGER_RULE: &str = "ledger_rule";
}

/// Global origin table. Each value has one meaning.
///
/// | value | name |
/// |------:|------|
/// | 0 | unspecified |
/// | 1 | vm.require |
/// | 2 | vm.throw |
/// | 3 | vm.abort_assert |
/// | 4 | vm.reject_return |
/// | 5 | vm.other |
/// | 10 | action/ledger |
/// | 11 | invalid_format |
/// | 12 | not_found |
/// | 13 | missing_param_section |
/// | 14 | missing_registry_entry |
/// | 15 | already_registered |
/// | 16 | unsupported |
/// | 17 | out_of_gas |
/// | 18 | entry_limit |
/// | 19 | no vm port attached |
/// | 20 | storage.read |
/// | 21 | storage.decode |
pub mod origin {
    pub const UNSPECIFIED: u8 = 0;
    pub const VM_REQUIRE: u8 = 1;
    pub const VM_THROW: u8 = 2;
    pub const VM_ABORT_ASSERT: u8 = 3;
    pub const VM_REJECT_RETURN: u8 = 4;
    pub const VM_OTHER: u8 = 5;
    pub const ACTION_LEDGER: u8 = 10;
    pub const INVALID_FORMAT: u8 = 11;
    pub const NOT_FOUND: u8 = 12;
    pub const MISSING_PARAM: u8 = 13;
    pub const MISSING_REGISTRY: u8 = 14;
    pub const ALREADY_REGISTERED: u8 = 15;
    pub const UNSUPPORTED: u8 = 16;
    pub const OUT_OF_GAS: u8 = 17;
    pub const ENTRY_LIMIT: u8 = 18;
    pub const NO_PORT: u8 = 19;
    pub const STORAGE_READ: u8 = 20;
    pub const STORAGE_DECODE: u8 = 21;
}

/// VM `ItrErrCode` values the execution boundary cares about. Non-VM errors
/// use `code == 0` unless they are the fatal storage classes.
pub mod itr {
    pub const CAST_BE_VALUE_FAIL: u8 = 76;
    pub const ACT_CALL_ERROR: u8 = 95;
    pub const ACT_CALL_REVERT: u8 = 96;
    pub const USER_ABORT: u8 = 150;
    pub const THROW_ABORT: u8 = 151;
    pub const STATE_READ_FAILED: u8 = 161;
    pub const STATE_DECODE_FAILED: u8 = 162;
}

/// Generic handling class. Only revert is swallowed by a future Select.
/// Any fault, including fatal storage failures, fails the enclosing node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Captured by an enclosing revert scope (future Select; If condition).
    Revert,
    /// Not swallowed. Fatal storage failures are faults with `code` 161 or 162.
    Fault,
}

impl ErrorKind {
    /// Two reverts stay revert. Any fault upgrades the pair to fault.
    pub fn merge_upgrade(self, other: ErrorKind) -> ErrorKind {
        match (self, other) {
            (ErrorKind::Revert, ErrorKind::Revert) => ErrorKind::Revert,
            _ => ErrorKind::Fault,
        }
    }
}

/// The single error of the execution stack.
pub struct Error {
    pub kind: ErrorKind,
    /// `ItrErrCode`. Non-VM errors are 0, except fatal storage (161 / 162).
    pub code: u8,
    /// See [`origin`].
    pub origin: u8,
    pub msg: String,
    extra_class: Option<&'static str>,
    /// throw / require / rejected return. May hold a composite value.
    pub value: Option<Arc<dyn Any + Send + Sync>>,
}

pub type Ret<T> = Result<T, Error>;
/// `Rerr`: result without a payload.
pub type Rerr = Result<(), Error>;

/// Plain owned byte vector. Formerly (skeleton era) named `Bytes`; spec §3
/// renames it so `Bytes` can mean the shared `Arc<Vec<u8>>` + range buffer
/// (see [`bytes::Bytes`]).
pub type RawBytes = Vec<u8>;

impl Clone for Error {
    fn clone(&self) -> Self {
        Error {
            kind: self.kind,
            code: self.code,
            origin: self.origin,
            msg: self.msg.clone(),
            extra_class: self.extra_class,
            value: self.value.clone(),
        }
    }
}

impl PartialEq for Error {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.code == other.code
            && self.origin == other.origin
            && self.msg == other.msg
            && self.extra_class == other.extra_class
            && match (&self.value, &other.value) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl Eq for Error {}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Error")
            .field("kind", &self.kind)
            .field("code", &self.code)
            .field("origin", &self.origin)
            .field("msg", &self.msg)
            .field("extra_class", &self.extra_class)
            .field("value", &self.value.as_ref().map(|_| "Some"))
            .finish()
    }
}

impl Error {
    pub fn new(kind: ErrorKind, msg: impl Into<String>) -> Self {
        Error {
            kind,
            code: 0,
            origin: origin::UNSPECIFIED,
            msg: msg.into(),
            extra_class: None,
            value: None,
        }
    }

    pub fn fault(msg: impl Into<String>) -> Self {
        Self::new(ErrorKind::Fault, msg)
    }

    pub fn revert(msg: impl Into<String>) -> Self {
        Self::new(ErrorKind::Revert, msg)
    }

    pub fn fault_origin(origin: u8, msg: impl Into<String>) -> Self {
        Error {
            kind: ErrorKind::Fault,
            code: 0,
            origin,
            msg: msg.into(),
            extra_class: None,
            value: None,
        }
    }

    /// Fault (or fatal storage) classified by a stable class string.
    pub fn from_class(class: &'static str, msg: impl Into<String>) -> Self {
        match class_origin(class) {
            Some((origin, code)) => Self::from_itr(code, origin, msg),
            None => Self::fault(msg).with_extra_class(class),
        }
    }

    /// Attach an additional class while preserving the origin and VM code.
    pub fn with_extra_class(mut self, class: &'static str) -> Self {
        self.extra_class = Some(class);
        self
    }

    /// `ItrErr(code, msg)` → this error.
    /// 96 is revert; 161 and 162 are fatal faults; every other code is a fault.
    pub fn from_itr(code: u8, origin: u8, msg: impl Into<String>) -> Self {
        let kind = if code == itr::ACT_CALL_REVERT {
            ErrorKind::Revert
        } else {
            ErrorKind::Fault
        };
        Error {
            kind,
            code,
            origin,
            msg: msg.into(),
            extra_class: None,
            value: None,
        }
    }

    pub fn with_value(mut self, value: Arc<dyn Any + Send + Sync>) -> Self {
        self.value = Some(value);
        self
    }

    pub fn is_revert(&self) -> bool {
        self.kind == ErrorKind::Revert
    }

    pub fn is_fault(&self) -> bool {
        self.kind == ErrorKind::Fault
    }

    /// Old Abort: the engine stops. Not a kind.
    pub fn is_fatal(&self) -> bool {
        self.code == itr::STATE_READ_FAILED || self.code == itr::STATE_DECODE_FAILED
    }

    /// Stable class string for this origin, when the origin is one of the
    /// named classes. VM origins have no class string.
    pub fn class(&self) -> Option<&'static str> {
        Some(match self.origin {
            origin::ACTION_LEDGER => codes::LEDGER_RULE,
            origin::INVALID_FORMAT => codes::INVALID_FORMAT,
            origin::NOT_FOUND => codes::NOT_FOUND,
            origin::MISSING_PARAM => codes::MISSING_PARAM_SECTION,
            origin::MISSING_REGISTRY => codes::MISSING_REGISTRY_ENTRY,
            origin::ALREADY_REGISTERED => codes::ALREADY_REGISTERED,
            origin::UNSUPPORTED => codes::UNSUPPORTED,
            origin::OUT_OF_GAS => codes::OUT_OF_GAS,
            origin::ENTRY_LIMIT => codes::ENTRY_LIMIT,
            origin::STORAGE_READ => codes::STORAGE_READ_FAILED,
            origin::STORAGE_DECODE => codes::STATE_DECODE_FAILED,
            _ => return None,
        })
    }

    /// Check both the origin's class and any additional class.
    pub fn is(&self, class: &str) -> bool {
        self.class() == Some(class) || self.extra_class == Some(class)
    }

    /// Back to a VM code: revert → 96; fatal decode → 162; other fatal → 161;
    /// otherwise 95.
    pub fn to_itr_code(&self) -> u8 {
        if self.is_revert() {
            itr::ACT_CALL_REVERT
        } else if self.is_fatal()
            && (self.code == itr::STATE_DECODE_FAILED || self.origin == origin::STORAGE_DECODE)
        {
            itr::STATE_DECODE_FAILED
        } else if self.is_fatal() {
            itr::STATE_READ_FAILED
        } else {
            itr::ACT_CALL_ERROR
        }
    }

    /// Two reverts stay revert. Any fault makes the result a fault.
    /// A fatal code on either side is kept.
    pub fn merge_upgrade(self, other: Self) -> Self {
        let kind = self.kind.merge_upgrade(other.kind);
        let self_primary = !matches!(
            (self.kind, other.kind),
            (ErrorKind::Revert, ErrorKind::Fault)
        );
        let (mut primary, secondary) = if self_primary {
            (self, other)
        } else {
            (other, self)
        };
        if secondary.is_fatal() && !primary.is_fatal() {
            primary.code = secondary.code;
            primary.origin = secondary.origin;
            primary.extra_class = secondary.extra_class.or(primary.extra_class);
        } else {
            primary.extra_class = primary.extra_class.or(secondary.extra_class);
        }
        if !secondary.msg.is_empty() && !primary.msg.contains(&secondary.msg) {
            primary.msg = format!("{} | secondary: {}", primary.msg, secondary.msg);
        }
        primary.kind = kind;
        if primary.value.is_none() {
            primary.value = secondary.value;
        }
        primary
    }
}

fn class_origin(class: &str) -> Option<(u8, u8)> {
    Some(match class {
        codes::LEDGER_RULE => (origin::ACTION_LEDGER, 0),
        codes::INVALID_FORMAT => (origin::INVALID_FORMAT, 0),
        codes::NOT_FOUND => (origin::NOT_FOUND, 0),
        codes::MISSING_PARAM_SECTION => (origin::MISSING_PARAM, 0),
        codes::MISSING_REGISTRY_ENTRY => (origin::MISSING_REGISTRY, 0),
        codes::ALREADY_REGISTERED => (origin::ALREADY_REGISTERED, 0),
        codes::UNSUPPORTED => (origin::UNSUPPORTED, 0),
        codes::OUT_OF_GAS => (origin::OUT_OF_GAS, 0),
        codes::ENTRY_LIMIT => (origin::ENTRY_LIMIT, 0),
        codes::STORAGE_READ_FAILED => (origin::STORAGE_READ, itr::STATE_READ_FAILED),
        codes::STATE_DECODE_FAILED => (origin::STORAGE_DECODE, itr::STATE_DECODE_FAILED),
        _ => return None,
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ErrorKind::Revert => write!(f, "[revert] {}", self.msg),
            ErrorKind::Fault => write!(f, "{}", self.msg),
        }
    }
}

impl std::error::Error for Error {}

/// Plain fault without a class string.
pub fn err(msg: impl Into<String>) -> Error {
    Error::fault(msg)
}

/// Fault carrying a stable class string (fatal when the class is storage).
pub fn errc(class: &'static str, msg: impl Into<String>) -> Error {
    Error::from_class(class, msg)
}

/// Formatted fault.
#[macro_export]
macro_rules! errf {
    ($($arg:tt)*) => {
        $crate::Error::fault(format!($($arg)*))
    };
}

/// Formatted fault.
#[macro_export]
macro_rules! faultf {
    ($($arg:tt)*) => {
        $crate::Error::fault(format!($($arg)*))
    };
}

/// Formatted revert.
#[macro_export]
macro_rules! revertf {
    ($($arg:tt)*) => {
        $crate::Error::revert(format!($($arg)*))
    };
}

/// Formatted fault with a stable class string.
#[macro_export]
macro_rules! errfc {
    ($code:expr, $($arg:tt)*) => {
        $crate::errc($code, format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_upgrade_revert_and_fault() {
        assert_eq!(
            ErrorKind::Revert.merge_upgrade(ErrorKind::Revert),
            ErrorKind::Revert
        );
        assert_eq!(
            ErrorKind::Revert.merge_upgrade(ErrorKind::Fault),
            ErrorKind::Fault
        );
        assert_eq!(
            ErrorKind::Fault.merge_upgrade(ErrorKind::Revert),
            ErrorKind::Fault
        );
        assert_eq!(
            ErrorKind::Fault.merge_upgrade(ErrorKind::Fault),
            ErrorKind::Fault
        );

        let merged = Error::revert("biz").merge_upgrade(Error::fault("settle"));
        assert!(merged.is_fault(), "{merged:?}");
        assert!(merged.msg.contains("settle"), "{merged}");
        assert!(merged.msg.contains("biz"), "{merged}");
    }

    #[test]
    fn fatal_is_code_not_kind() {
        let read = errc(codes::STORAGE_READ_FAILED, "disk");
        assert!(read.is_fault());
        assert!(read.is_fatal());
        assert_eq!(read.code, itr::STATE_READ_FAILED);
        assert_eq!(read.origin, origin::STORAGE_READ);
        assert!(read.is(codes::STORAGE_READ_FAILED));
        assert_eq!(read.to_itr_code(), itr::STATE_READ_FAILED);

        let decode = errc(codes::STATE_DECODE_FAILED, "bytes");
        assert!(decode.is_fatal());
        assert_eq!(decode.to_itr_code(), itr::STATE_DECODE_FAILED);

        let fault = Error::fault("ordinary");
        assert!(!fault.is_fatal());
        assert_eq!(fault.to_itr_code(), itr::ACT_CALL_ERROR);
    }

    #[test]
    fn itr_round_trip() {
        let rev = Error::from_itr(itr::ACT_CALL_REVERT, origin::VM_OTHER, "user revert");
        assert!(rev.is_revert());
        assert_eq!(rev.to_itr_code(), itr::ACT_CALL_REVERT);

        let read = Error::from_itr(itr::STATE_READ_FAILED, origin::STORAGE_READ, "disk");
        assert!(read.is_fatal() && read.is_fault() && !read.is_revert());
        assert_eq!(read.to_itr_code(), itr::STATE_READ_FAILED);

        let other = Error::from_itr(itr::THROW_ABORT, origin::VM_THROW, "throw");
        assert!(other.is_fault() && !other.is_fatal());
        assert_eq!(other.to_itr_code(), itr::ACT_CALL_ERROR);
    }

    #[test]
    fn execution_values_cannot_forge_or_overwrite_classes() {
        const CLASS: &str = "engine_invariant";
        let payload = Arc::new(codes::STATE_DECODE_FAILED.to_string());
        let bare = Error::from_class(CLASS, "engine");
        assert!(bare.value.is_none());
        assert_eq!(bare.class(), None);

        let tagged = bare.with_value(payload.clone());
        let cloned = tagged.clone();
        assert_eq!(cloned, tagged);
        assert!(cloned.is(CLASS));
        assert!(!cloned.is(codes::STATE_DECODE_FAILED));
        assert!(!cloned.is_fatal());
        let forged = Error::revert("user").with_value(Arc::new(CLASS.to_string()));
        assert!(!forged.is(CLASS));

        let primary = Error::fault("first").with_value(payload);
        let merged = primary.merge_upgrade(tagged);
        assert!(merged.is(CLASS));
        assert!(!merged.is(codes::STATE_DECODE_FAILED));
        let merged_value = merged.value.unwrap();
        assert_eq!(merged_value.downcast_ref::<String>().unwrap(), codes::STATE_DECODE_FAILED);
    }

    #[test]
    fn fatal_origin_and_extra_class_survive_merge() {
        const CLASS: &str = "engine_invariant";
        const FIRST: &str = "first_fault";
        let payload = Arc::new("first payload".to_string());
        let first = errc(FIRST, "first").with_value(payload.clone());
        let fatal = errc(codes::STATE_DECODE_FAILED, "disk").with_extra_class(CLASS);
        let merged = first.clone().merge_upgrade(fatal);
        assert!(merged.is(CLASS));
        assert!(!merged.is(FIRST));
        assert!(merged.is(codes::STATE_DECODE_FAILED));
        assert_eq!(merged.class(), Some(codes::STATE_DECODE_FAILED));
        assert_eq!(merged.origin, origin::STORAGE_DECODE);
        assert_eq!(merged.to_itr_code(), itr::STATE_DECODE_FAILED);
        assert!(merged.is_fatal());
        assert_eq!(merged.value.unwrap().downcast_ref::<String>(), Some(payload.as_ref()));

        let merged = first.merge_upgrade(errc(codes::STATE_DECODE_FAILED, "disk"));
        assert!(merged.is(FIRST));
        assert!(merged.is(codes::STATE_DECODE_FAILED));
    }

    #[test]
    fn merge_keeps_fatal_code() {
        let merged = Error::revert("biz").merge_upgrade(errc(codes::STORAGE_READ_FAILED, "disk"));
        assert!(merged.is_fault());
        assert!(merged.is_fatal());
        assert_eq!(merged.code, itr::STATE_READ_FAILED);
    }
}
