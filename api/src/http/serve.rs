//! Bind the HTTP listener and run the routers with their host limits and shutdown
//! signal.

use super::{middleware, response::HttpStatus, Output, Routes};
use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use sys::shutdown::ShutdownHandle;
use sys::{errf, Rerr, Ret};
use tokio::sync::Semaphore;

#[derive(Clone, Copy, Debug)]
pub struct ServerConfig {
    pub enable: bool,
    pub debug_routes: bool,
    pub listen_ip: IpAddr,
    pub listen_port: u16,
    pub max_size: usize,
}
impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            enable: false,
            debug_routes: false,
            listen_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            listen_port: 8082,
            max_size: 10 * 1024 * 1024,
        }
    }
}

impl Routes {
    pub fn serve(
        self,
        config: ServerConfig,
        max_body: usize,
        stop: impl Into<ShutdownHandle>,
    ) -> Ret<impl std::future::Future<Output = Rerr> + Send + 'static> {
        let stop = stop.into();
        let socket =
            std::net::TcpListener::bind(SocketAddr::new(config.listen_ip, config.listen_port))
                .map_err(|e| errf!("bind API: {e}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|e| errf!("API socket: {e}"))?;
        let listener =
            tokio::net::TcpListener::from_std(socket).map_err(|e| errf!("API listener: {e}"))?;
        let policy = self.policy;
        let recovery = Arc::new(self.recovery);
        let versioned = Arc::new(self.versioned);
        let aliases = Arc::new(self.aliases);
        let router =
            self.router
                .layer(middleware::from_fn(
                    move |req: Request, next: Next| async move {
                        tokio::time::timeout(Duration::from_secs(30), next.run(req))
                            .await
                            .unwrap_or_else(|_| policy.retry("request timeout"))
                    },
                ))
                .merge(self.submissions.layer(middleware::from_fn(
                    move |req: Request, next: Next| {
                        let by = recovery.get(req.uri().path()).copied();
                        async move {
                            tokio::time::timeout(Duration::from_secs(30), next.run(req))
                                .await
                                .unwrap_or_else(|_| {
                                    policy.render(Output::Json((policy.submission_timeout)(by)))
                                })
                        }
                    },
                )))
                .merge(self.polls)
                .layer(DefaultBodyLimit::max(max_body))
                .layer(axum::Extension(stop.clone()))
                .layer(axum::Extension(Arc::new(Semaphore::new(32))));
        // Dispatch the version prefix before Axum matches the original routes.
        let router = axum::Router::new()
            .fallback_service(router)
            .layer(middleware::from_fn(move |mut req: Request, next: Next| {
                let v2 = !versioned.is_empty() && req.uri().path().starts_with("/v2/");
                let invalid = v2 && !rewrite(&mut req, &versioned, &aliases);
                async move {
                    if invalid {
                        let body = json!({
                            "ret": 1, "code": "invalid_selector",
                            "err": "invalid or conflicting path selector",
                        });
                        return finish(policy.render(Output::Json(body)), true);
                    }
                    finish(next.run(req).await, v2)
                }
            }));
        Ok(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { stop.cancelled().await })
            .await
            .map_err(|e| errf!("serve API: {e}"))
        })
    }
}

fn finish(mut r: axum::response::Response, v2: bool) -> axum::response::Response {
    let status = r.status();
    if !status.is_success() {
        let code = match status.as_u16() {
            404 => "route_not_found",
            405 => "method_not_allowed",
            413 => "body_too_large",
            _ => "http_error",
        };
        let allow = r.headers().get("allow").cloned();
        r = Json(json!({"ret":1,"err":status.to_string(),"code":code})).into_response();
        if v2 {
            *r.status_mut() = status;
            if let Some(value) = allow {
                r.headers_mut().insert("allow", value);
            }
        }
    } else if v2 {
        if let Some(HttpStatus(status)) = r.extensions_mut().remove::<HttpStatus>() {
            *r.status_mut() = status;
        }
    }
    r.headers_mut().insert(
        "cache-control",
        axum::http::HeaderValue::from_static("no-store"),
    );
    r
}

fn rewrite(req: &mut Request, paths: &[&str], aliases: &[super::ReadAlias]) -> bool {
    let path = &req.uri().path()[3..];
    let mut target = None;
    if paths.contains(&path) {
        target = Some(req.uri().path_and_query().unwrap().as_str()[3..].to_owned());
    } else {
        for alias in aliases {
            let Some(id) = path
                .strip_prefix(alias.prefix)
                .and_then(|s| s.strip_suffix(alias.suffix))
            else {
                continue;
            };
            if id.contains('/') || !paths.contains(&alias.target) {
                continue;
            }
            let Ok(axum::extract::Query(params)) =
                axum::extract::Query::<super::Params>::try_from_uri(req.uri())
            else {
                return false;
            };
            if id.is_empty()
                || !id.bytes().all(|b| b.is_ascii_alphanumeric())
                || alias
                    .conflicts
                    .iter()
                    .any(|name| params.contains_key(*name))
            {
                return false;
            }
            let query = req.uri().query().unwrap_or_default();
            target = Some(format!("{}?{}={}&{}", alias.target, alias.param, id, query));
            break;
        }
    }
    if let Some(target) = target {
        let Ok(uri) = target.parse() else {
            return false;
        };
        *req.uri_mut() = uri;
    }
    true
}
