//! Convert route results into binary or JSON responses, preserving retryable errors.

use super::{Body, Response};
use serde_json::{json, Value};

use crate::Output;
use http::StatusCode;

/// The host owns its application error vocabulary, v2 status mapping,
/// submission recovery hints, and continuation header.
#[derive(Clone, Copy)]
pub struct ResponsePolicy {
    pub failure: fn(&sys::Error, bool) -> Value,
    pub status: fn(&mut Value) -> StatusCode,
    pub submission_timeout: fn(Option<&str>) -> Value,
    pub next_header: &'static str,
}

impl Default for ResponsePolicy {
    fn default() -> Self {
        Self {
            failure: |error, retry| {
                let mut body = json!({"ret":if retry {2} else {1},"err":error.to_string()});
                if let Some(code) = error.class() {
                    body["code"] = json!(code);
                }
                if retry {
                    body["retry"] = json!(true);
                }
                body
            },
            status: |body| {
                if body["ret"] != 0 && body.get("code").is_none() {
                    body["code"] = json!("request_failed");
                }
                match body["ret"].as_u64() {
                    Some(2) => StatusCode::SERVICE_UNAVAILABLE,
                    Some(1) => StatusCode::BAD_REQUEST,
                    _ => StatusCode::OK,
                }
            },
            submission_timeout: |_| json!({"ret":2,"retry":false,"err":"request timeout"}),
            next_header: "x-next-cursor",
        }
    }
}

impl ResponsePolicy {
    pub(super) fn classified(
        self,
        error: sys::Error,
        retry_if: fn(&sys::Error) -> bool,
    ) -> Response {
        self.render(Output::Json((self.failure)(&error, retry_if(&error))))
    }

    pub(super) fn retry(self, msg: impl ToString) -> Response {
        self.render(retry(msg))
    }

    pub(super) fn error(self, msg: impl ToString) -> Response {
        self.render(Output::Json(
            json!({"ret":1,"err":msg.to_string(),"code":"request_failed"}),
        ))
    }

    pub(super) fn render(self, output: Output) -> Response {
        match output {
            Output::Html(page) => response("text/html; charset=utf-8", page),
            Output::Json(mut v) => {
                if v.get("ret").is_none() {
                    v["ret"] = json!(0);
                }
                let status = (self.status)(&mut v);
                let mut r = json_response(v);
                r.extensions_mut().insert(HttpStatus(status));
                r
            }
            Output::Data {
                bytes,
                binary,
                next,
            } => {
                let mut r = response(
                    if binary {
                        "application/octet-stream"
                    } else {
                        "text/plain"
                    },
                    bytes,
                );
                if let Some(h) = next {
                    r.headers_mut().insert(self.next_header, h.into());
                }
                r
            }
        }
    }
}
pub fn retry(message: impl ToString) -> Output {
    Output::Json(
        json!({"ret":2,"retry":true,"err":message.to_string(),"code":"temporarily_unavailable"}),
    )
}

#[derive(Clone, Copy)]
pub(super) struct HttpStatus(pub StatusCode);

pub(super) fn json_response(value: Value) -> Response {
    response(
        "application/json",
        serde_json::to_vec(&value).expect("JSON value"),
    )
}

fn response(content_type: &'static str, body: impl Into<Body>) -> Response {
    http::Response::builder()
        .header("content-type", content_type)
        .body(body.into())
        .expect("response headers")
}
