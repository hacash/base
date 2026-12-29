#![forbid(unsafe_code)]

//! Query parsing, pagination and response values work without an HTTP runtime.
//! Enable the default HTTP feature to serve routes with a shared shutdown gate.

#[cfg(feature = "http")]
pub mod http;
mod query;

pub use query::{decimal, encoded_len, wire, Page, PageBudget, Query};
use serde_json::Value;

pub type Params = std::collections::HashMap<String, String>;

pub enum Output {
    Html(String),
    Json(Value),
    Data {
        bytes: Vec<u8>,
        binary: bool,
        next: Option<u64>,
    },
}
