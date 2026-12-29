//! Shared fault class strings, generic origins and fatal storage codes.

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
    /// The feature is not part of this skeleton build.
    pub const UNSUPPORTED: &str = "unsupported";
}

/// Stable origins for shared failures. Higher layers own domain-specific origins.
pub mod origin {
    pub const UNSPECIFIED: u8 = 0;
    pub const INVALID_FORMAT: u8 = 11;
    pub const NOT_FOUND: u8 = 12;
    pub const UNSUPPORTED: u8 = 16;
    pub const STORAGE_READ: u8 = 20;
    pub const STORAGE_DECODE: u8 = 21;
}

/// Only trusted persistent storage errors can stop execution at the engine boundary.
pub mod storage_code {
    pub const STATE_READ_FAILED: u16 = 581;
    pub const STATE_DECODE_FAILED: u16 = 582;
}
