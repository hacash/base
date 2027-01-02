//! Route matching and request deadlines shared by HTTP backends.
use super::response::{json_response, HttpStatus};
use super::*;
use futures::future::BoxFuture;
use serde_json::json;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr};
use sys::shutdown::ShutdownHandle;
use sys::Rerr;

pub type ServiceTask = BoxFuture<'static, Rerr>;

/// Bind before returning the future so the host can report startup failures.
pub trait Server: Send + Sync {
    fn serve(
        &self,
        routes: Routes,
        config: ServerConfig,
        max_body: usize,
        stop: ShutdownHandle,
    ) -> Ret<ServiceTask>;
}

pub trait Executor: Send + Sync {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send>);
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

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

fn finish(mut r: Response, v2: bool) -> Response {
    let status = r.status();
    if !status.is_success() {
        let code = match status.as_u16() {
            404 => "route_not_found",
            405 => "method_not_allowed",
            413 => "body_too_large",
            _ => "http_error",
        };
        let allow = r.headers().get("allow").cloned();
        r = json_response(json!({"ret":1,"err":status.to_string(),"code":code}));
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
    r.headers_mut()
        .insert("cache-control", http::HeaderValue::from_static("no-store"));
    r
}

fn rewrite(req: &mut Uri, paths: &[&str], aliases: &[super::ReadAlias]) -> bool {
    let path = &req.path()[3..];
    let mut target = None;
    if paths.contains(&path) {
        target = Some(req.path_and_query().unwrap().as_str()[3..].to_owned());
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
            let Ok(params) = parse_query(req) else {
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
            let query = req.query().unwrap_or_default();
            target = Some(format!("{}?{}={}&{}", alias.target, alias.param, id, query));
            break;
        }
    }
    if let Some(target) = target {
        let Ok(uri) = target.parse() else {
            return false;
        };
        *req = uri;
    }
    true
}

pub struct Service {
    routes: Routes,
    context: Context,
    max_body: usize,
}

impl Service {
    pub fn new(
        routes: Routes,
        executor: Arc<dyn Executor>,
        max_body: usize,
        stop: ShutdownHandle,
    ) -> Self {
        let context = Context {
            policy: routes.policy,
            retry_if: routes.retry_if,
            slots: Arc::new(Slots::new(32)),
            executor,
            stop,
        };
        Self {
            routes,
            context,
            max_body,
        }
    }

    /// The backend reads the body only for routes that consume it.
    pub async fn dispatch<F: Future<Output = Result<Body, StatusCode>>>(
        &self,
        method: Method,
        uri: Uri,
        peer: SocketAddr,
        read_body: impl FnOnce(usize) -> F,
    ) -> Response {
        self.dispatch_with_headers(method, uri, http::HeaderMap::new(), peer, read_body)
            .await
    }

    /// Preserve request headers for mounted applications. Built-in routes
    /// keep the node's normal parameter parsing and v1/v2 response policies.
    pub async fn dispatch_with_headers<F: Future<Output = Result<Body, StatusCode>>>(
        &self,
        method: Method,
        mut uri: Uri,
        headers: http::HeaderMap,
        peer: SocketAddr,
        read_body: impl FnOnce(usize) -> F,
    ) -> Response {
        let paths = &self.routes.versioned;
        let v2 = !paths.is_empty() && uri.path().starts_with("/v2/");
        let mut response = if let Some(mount) = self
            .routes
            .mounts
            .iter()
            .find(|m| uri.path().starts_with(m.prefix))
        {
            let request = async {
                let Some(_hold) = self.context.stop.try_hold() else {
                    return failure(StatusCode::SERVICE_UNAVAILABLE);
                };
                let Some(_slot) = self.context.slots.acquire() else {
                    return failure(StatusCode::SERVICE_UNAVAILABLE);
                };
                let body = match read_body(self.max_body).await {
                    Ok(body) if body.len() <= self.max_body => body,
                    Ok(_) => return failure(StatusCode::PAYLOAD_TOO_LARGE),
                    Err(status) => return failure(status),
                };
                let mut req = http::Request::new(body);
                *req.method_mut() = method.clone();
                *req.uri_mut() = uri;
                *req.headers_mut() = headers;
                (mount.handle)(req).await
            };
            match select(
                std::pin::pin!(request),
                self.context.executor.sleep(Duration::from_secs(30)),
            )
            .await
            {
                Either::Left((response, _)) => response,
                Either::Right(_) => failure(StatusCode::GATEWAY_TIMEOUT),
            }
        } else {
            let response = if v2 && !rewrite(&mut uri, paths, &self.routes.aliases) {
                self.context.policy.render(Output::Json(json!({
                    "ret": 1, "code": "invalid_selector",
                    "err": "invalid or conflicting path selector",
                })))
            } else {
                self.match_route(&method, &uri, peer, read_body).await
            };
            finish(response, v2)
        };
        if method == Method::HEAD {
            let len = response.body().len();
            response.headers_mut().insert("content-length", len.into());
            response.body_mut().clear();
        }
        response
    }

    async fn match_route<F: Future<Output = Result<Body, StatusCode>>>(
        &self,
        method: &Method,
        uri: &Uri,
        peer: SocketAddr,
        read_body: impl FnOnce(usize) -> F,
    ) -> Response {
        let path = uri.path();
        let method = if method == Method::HEAD {
            "GET"
        } else {
            method.as_str()
        };
        let handlers = &self.routes.handlers;
        let Some(handler) = handlers.get(&(path, method)) else {
            let allow = match (
                handlers.contains_key(&(path, "GET")),
                handlers.contains_key(&(path, "POST")),
            ) {
                (true, true) => "GET,HEAD,POST",
                (true, false) => "GET,HEAD",
                (false, true) => "POST",
                (false, false) => return failure(StatusCode::NOT_FOUND),
            };
            let mut response = failure(StatusCode::METHOD_NOT_ALLOWED);
            response
                .headers_mut()
                .insert("allow", http::HeaderValue::from_static(allow));
            return response;
        };
        if let Handler::Document(body) = handler {
            return http::Response::builder()
                .header("content-type", "application/json")
                .body(body.clone())
                .unwrap();
        }
        let Ok(params) = parse_query(uri) else {
            return failure(StatusCode::BAD_REQUEST);
        };
        let context = &self.context;
        match handler {
            Handler::Poll(poll) => poll(context.clone(), params).await,
            Handler::Call(mode, call) => {
                let request = async {
                    let body = match read_body(self.max_body).await {
                        Ok(body) if body.len() <= self.max_body => body,
                        Ok(_) => return failure(StatusCode::PAYLOAD_TOO_LARGE),
                        Err(status) => return failure(status),
                    };
                    self.call(*mode, call.clone(), peer, params, body).await
                };
                match select(
                    std::pin::pin!(request),
                    context.executor.sleep(Duration::from_secs(30)),
                )
                .await
                {
                    Either::Left((response, _)) => response,
                    Either::Right(_) if *mode == Mode::Submit => {
                        let by = self.routes.recovery.get(path).copied();
                        context
                            .policy
                            .render(Output::Json((context.policy.submission_timeout)(by)))
                    }
                    Either::Right(_) => context.policy.retry("request timeout"),
                }
            }
            Handler::Document(_) => unreachable!(),
        }
    }

    async fn call(
        &self,
        mode: Mode,
        handler: Call,
        peer: SocketAddr,
        params: Params,
        body: Body,
    ) -> Response {
        let context = &self.context;
        let policy = context.policy;
        let limited = mode == Mode::Sandbox;
        let busy = || {
            policy.retry(if limited {
                "sandbox busy"
            } else {
                "server busy"
            })
        };
        let Some(hold) = context.stop.try_hold() else {
            return policy.retry("server stopping");
        };
        let Some(permit) = context.slots.acquire() else {
            return busy();
        };
        let guard = if limited {
            let Some(guard) = self.routes.sandbox.acquire(peer.ip()) else {
                return busy();
            };
            Some(guard)
        } else {
            None
        };
        let deadline = Instant::now() + Duration::from_secs(if limited { 5 } else { 30 });
        let task = context.blocking(move || {
            let _guards = (hold, permit, guard);
            handler(params, body, deadline).map(|out| policy.render(out))
        });
        let result = if limited {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match select(task, context.executor.sleep(remaining)).await {
                Either::Left((result, _)) => result,
                Either::Right(_) => return policy.error("sandbox_wall_clock_timeout"),
            }
        } else {
            task.await
        };
        match result {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => policy.classified(error, context.retry_if),
            Err(_) => policy.error("request task failed"),
        }
    }
}

fn failure(status: StatusCode) -> Response {
    http::Response::builder()
        .status(status)
        .body(Body::new())
        .unwrap()
}

fn parse_query(uri: &Uri) -> Result<Params, serde_urlencoded::de::Error> {
    serde_urlencoded::from_str(uri.query().unwrap_or_default())
}
