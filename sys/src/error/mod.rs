//! Error classification, execution origins and the storage fault boundary.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

mod catalog;
mod classification;
mod macros;
pub use catalog::{codes, origin, storage_code};
pub use classification::OriginClass;

/// Generic handling class. Higher layers decide when to catch a revert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// May be captured by an enclosing revert scope.
    Revert,
    /// Not swallowed. Fatal storage failures are faults with `code` 581 or 582.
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

/// Shared failure carrier.
pub struct Error {
    pub kind: ErrorKind,
    /// Numeric detail retained across module boundaries. Storage uses 581 and 582.
    pub code: u16,
    /// See [`origin`].
    pub origin: u8,
    pub msg: String,
    domain: Option<&'static OriginClass>,
    extra_class: Option<&'static str>,
    /// Optional application payload independent of the classification.
    pub value: Option<Arc<dyn Any + Send + Sync>>,
}

pub type Ret<T> = Result<T, Error>;
/// `Rerr`: result without a payload.
pub type Rerr = Result<(), Error>;

impl Clone for Error {
    fn clone(&self) -> Self {
        Error {
            kind: self.kind,
            code: self.code,
            origin: self.origin,
            msg: self.msg.clone(),
            domain: self.domain,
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
            && self.domain == other.domain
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
            domain: None,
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
            domain: None,
            extra_class: None,
            value: None,
        }
    }

    pub fn with_value(mut self, value: Arc<dyn Any + Send + Sync>) -> Self {
        self.value = Some(value);
        self
    }

    /// Disallow recovery at this boundary without losing diagnostic or storage details.
    pub fn into_fault(mut self) -> Self {
        self.kind = ErrorKind::Fault;
        self
    }

    pub fn is_revert(&self) -> bool {
        self.kind == ErrorKind::Revert
    }

    pub fn is_fault(&self) -> bool {
        self.kind == ErrorKind::Fault
    }

    /// Fatal storage faults outrank ordinary faults, which outrank reverts.
    /// Keep the first error on ties. Fill missing details from the secondary.
    pub fn merge_upgrade(self, other: Self) -> Self {
        let priority = |e: &Self| (e.is_fatal(), e.is_fault());
        let (mut primary, secondary) = if priority(&self) >= priority(&other) {
            (self, other)
        } else {
            (other, self)
        };
        if primary.is_fatal() {
            primary.kind = ErrorKind::Fault;
        }
        primary.extra_class = primary.extra_class.or(secondary.extra_class);
        let detail = if secondary.msg.is_empty() {
            String::new()
        } else if secondary.is_fatal() {
            format!("[abort] {}", secondary.msg)
        } else if secondary.is_revert() {
            secondary.to_string()
        } else {
            secondary.msg
        };
        if !detail.is_empty() && !primary.msg.contains(&detail) {
            primary.msg.push_str(" | secondary: ");
            primary.msg.push_str(&detail);
        }
        primary.value = primary.value.or(secondary.value);
        primary
    }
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
