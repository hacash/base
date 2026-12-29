//! Translate stable error classes, including fatal storage faults.

use super::{codes, origin, storage_code, Error, ErrorKind};

/// A higher layer can attach its static classification to one error without
/// registering a global catalog. Built-in origins always take precedence.
#[derive(Debug, PartialEq, Eq)]
pub struct OriginClass {
    pub origin: u8,
    pub class: &'static str,
}

impl Error {
    /// Fault (or fatal storage) classified by a stable class string.
    pub fn from_class(class: &'static str, msg: impl Into<String>) -> Self {
        match class_origin(class) {
            Some((origin, code)) => Self::from_parts(ErrorKind::Fault, code, origin, msg),
            None => Self::fault(msg).with_extra_class(class),
        }
    }

    /// Preserve a domain classification when forwarding a numeric failure.
    pub fn with_origin_class(mut self, descriptor: &'static OriginClass) -> Self {
        self.origin = descriptor.origin;
        self.domain = Some(descriptor);
        self
    }

    /// Attach an additional class while preserving the origin and numeric code.
    pub fn with_extra_class(mut self, class: &'static str) -> Self {
        self.extra_class = Some(class);
        self
    }

    /// Preserve extension-specific details without interpreting their codes.
    pub fn from_parts(kind: ErrorKind, code: u16, origin: u8, msg: impl Into<String>) -> Self {
        Error {
            kind,
            code,
            origin,
            msg: msg.into(),
            domain: None,
            extra_class: None,
            value: None,
        }
    }

    /// Old Abort: the engine stops. Not a kind.
    pub fn is_fatal(&self) -> bool {
        self.code == storage_code::STATE_READ_FAILED
            || self.code == storage_code::STATE_DECODE_FAILED
    }

    /// Stable class string for this origin, when the origin is one of the
    /// named classes. Unknown origins have no class string.
    pub fn class(&self) -> Option<&'static str> {
        origin_class(self.origin).or_else(|| {
            self.domain
                .filter(|d| d.origin == self.origin)
                .map(|d| d.class)
        })
    }

    /// Check both the origin's class and any additional class.
    pub fn is(&self, class: &str) -> bool {
        self.class() == Some(class) || self.extra_class == Some(class)
    }
}

// Generate both lookups from one mapping, keeping a direct match on the origin.
macro_rules! error_classes {
    ($($class:ident => ($origin:ident, $code:expr)),+ $(,)?) => {
        fn class_origin(class: &str) -> Option<(u8, u16)> {
            match class {
                $(codes::$class => Some((origin::$origin, $code)),)+
                _ => None,
            }
        }

        fn origin_class(origin: u8) -> Option<&'static str> {
            match origin {
                $(origin::$origin => Some(codes::$class),)+
                _ => None,
            }
        }
    };
}

error_classes! {
    INVALID_FORMAT => (INVALID_FORMAT, 0),
    NOT_FOUND => (NOT_FOUND, 0),
    UNSUPPORTED => (UNSUPPORTED, 0),
    STORAGE_READ_FAILED => (STORAGE_READ, storage_code::STATE_READ_FAILED),
    STATE_DECODE_FAILED => (STORAGE_DECODE, storage_code::STATE_DECODE_FAILED),
}
