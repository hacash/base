//! Formatted constructors for faults and reverts. These macros expand at the caller.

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
