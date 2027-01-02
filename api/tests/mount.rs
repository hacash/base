#![cfg(feature = "http")]

use futures::{future::BoxFuture, FutureExt};
use hacash_api::http::{Body, Executor, Method, Response, Routes, Service, StatusCode};
use std::{sync::Arc, time::Duration};
use sys::shutdown::ShutdownHandle;

struct Inline;
impl Executor for Inline {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send>) {
        work();
    }

    fn sleep(&self, _: Duration) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}

fn request(service: &Service, method: Method, path: &str, body: &'static [u8]) -> Response {
    let mut headers = http::HeaderMap::new();
    headers.insert("x-test", http::HeaderValue::from_static("kept"));
    service
        .dispatch_with_headers(
            method,
            path.parse().unwrap(),
            headers,
            "127.0.0.1:1234".parse().unwrap(),
            |limit| async move {
                assert_eq!(limit, 8);
                Ok(Body::from_static(body))
            },
        )
        .now_or_never()
        .unwrap()
}

#[test]
fn mount_preserves_http_semantics_and_node_routes() {
    let mut routes = Routes::default();
    routes.document("/status", serde_json::json!({"node": true}));
    routes.register("/ping", false, |_, _| {
        Ok(hacash_api::http::Output::Json(
            serde_json::json!({"pong": true}),
        ))
    });
    routes.enable_v2();
    routes.mount("/v1/", |req| async move {
        assert_eq!(req.headers()["x-test"], "kept");
        assert_eq!(req.uri().query(), Some("a=%2B"));
        if req.method() == Method::POST {
            assert_eq!(req.body().as_ref(), b"payload");
        }
        http::Response::builder()
            .status(409)
            .header("x-source", "index")
            .body(Body::from_static(b"conflict"))
            .unwrap()
    });
    let service = Service::new(routes, Arc::new(Inline), 8, ShutdownHandle::new());
    let path = "/v1/query/block?a=%2B";
    let reply = request(&service, Method::POST, path, b"payload");
    assert_eq!(reply.status(), StatusCode::CONFLICT);
    assert_eq!(reply.headers()["x-source"], "index");
    assert_eq!(reply.body().as_ref(), b"conflict");
    let head = request(&service, Method::HEAD, path, b"");
    assert_eq!(head.status(), StatusCode::CONFLICT);
    assert_eq!(head.headers()["content-length"], "8");
    assert!(head.body().is_empty());
    assert_eq!(
        request(&service, Method::POST, path, b"oversized").status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let response = request(&service, Method::GET, "/status", b"");
    assert_eq!(response.body().as_ref(), br#"{"node":true}"#);
    assert_eq!(
        request(&service, Method::GET, "/v2/unknown", b"").status(),
        StatusCode::NOT_FOUND
    );
}

#[test]
#[should_panic(expected = "overlapping HTTP mount")]
fn cannot_shadow_an_existing_route() {
    let mut routes = Routes::default();
    routes.document("/v1/status", serde_json::Value::Null);
    routes.mount("/v1/", |_| async { Response::default() });
}
