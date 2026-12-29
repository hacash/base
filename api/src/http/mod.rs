//! HTTP transport shared by chain-specific and generic routes.
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Query};
use axum::middleware::{self};
use axum::routing::{get, post};
use axum::Router;
use sys::shutdown::ShutdownHandle;
use sys::Ret;
use tokio::sync::Semaphore;

mod response;
pub use axum::http::StatusCode;
pub use response::{retry, ResponsePolicy};

mod sandbox;
mod serve;
use sandbox::Sandbox;
pub use serve::ServerConfig;

pub use crate::{Output, Params};
pub use axum::body::Bytes as Body;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Query,
    Sandbox,
    Submit,
}

#[derive(Clone, Copy, Debug)]
pub struct Endpoint {
    pub method: &'static str,
    pub path: &'static str,
    pub mode: &'static str,
}

struct ReadAlias {
    prefix: &'static str,
    suffix: &'static str,
    param: &'static str,
    target: &'static str,
    conflicts: &'static [&'static str],
}

pub struct Routes {
    aliases: Vec<ReadAlias>,
    endpoints: Vec<Endpoint>,
    response_limit: usize,
    recovery: HashMap<&'static str, &'static str>,
    versioned: Vec<&'static str>,
    retry_if: fn(&sys::Error) -> bool,
    policy: ResponsePolicy,
    submissions: Router,
    router: Router,
    polls: Router,
    sandbox: Arc<Sandbox>,
}
impl Default for Routes {
    fn default() -> Self {
        Self::new(|_| false)
    }
}
impl Routes {
    pub fn new(retry_if: fn(&sys::Error) -> bool) -> Self {
        Self::with_policy(retry_if, ResponsePolicy::default())
    }

    pub fn with_policy(retry_if: fn(&sys::Error) -> bool, policy: ResponsePolicy) -> Self {
        Self {
            aliases: vec![],
            response_limit: ServerConfig::default().max_size,
            endpoints: vec![],
            versioned: vec![],
            recovery: HashMap::new(),
            router: Router::new(),
            polls: Router::new(),
            submissions: Router::new(),
            sandbox: Arc::default(),
            retry_if,
            policy,
        }
    }

    pub fn set_response_limit(&mut self, limit: usize) {
        self.response_limit = limit;
    }
    pub fn response_limit(&self) -> usize {
        self.response_limit
    }

    pub fn endpoints(&self) -> &[Endpoint] {
        &self.endpoints
    }

    /// Opt in only the paths already mounted by this host. Extensions registered
    /// later keep their own namespace and HTTP behavior.
    pub fn enable_v2(&mut self) {
        self.versioned = self.endpoints.iter().map(|e| e.path).collect();
    }

    pub fn read_alias(
        &mut self,
        prefix: &'static str,
        suffix: &'static str,
        param: &'static str,
        target: &'static str,
        conflicts: &'static [&'static str],
    ) {
        self.aliases.push(ReadAlias {
            prefix,
            suffix,
            param,
            target,
            conflicts,
        });
    }

    pub fn recovery(&mut self, path: &'static str, check_by: &'static str) {
        self.recovery.insert(path, check_by);
    }

    pub fn document(&mut self, path: &'static str, doc: serde_json::Value) {
        let bytes = Bytes::from(serde_json::to_vec(&doc).expect("JSON document"));
        self.router = std::mem::take(&mut self.router).route(
            path,
            get(move || {
                let body = bytes.clone();
                async move { ([("content-type", "application/json")], body) }
            }),
        );
    }

    /// Once admitted, a submission can outlive the client. Report an unknown
    /// outcome on timeout using the recovery policy supplied by the host.
    pub fn submit(
        &mut self,
        path: &'static str,
        post: bool,
        handler: impl Fn(Params, Bytes) -> Ret<Output> + Send + Sync + 'static,
    ) {
        self.route(path, post, Mode::Submit, move |p, b, _| handler(p, b))
    }

    pub fn register(
        &mut self,
        path: &'static str,
        write: bool,
        handler: impl Fn(Params, Bytes) -> Ret<Output> + Send + Sync + 'static,
    ) {
        self.route(path, write, Mode::Query, move |params, body, _| {
            handler(params, body)
        })
    }

    /// Long polls sleep asynchronously outside the ordinary request budget.
    /// Only the short state checks use a blocking thread. The final check
    /// receives true to let the route return its current state on timeout.
    /// The returned function counts active requests for this route.
    pub fn long_poll<F>(
        &mut self,
        path: &'static str,
        start: impl Fn(Params) -> Ret<(Duration, F)> + Send + Sync + 'static,
    ) -> impl Fn() -> usize + Send + Sync + 'static
    where
        F: FnMut(bool) -> Ret<Option<Output>> + Send + 'static,
    {
        self.endpoints.push(Endpoint {
            method: "GET",
            path,
            mode: "long_poll",
        });
        const LIMIT: usize = 128;
        let retry_if = self.retry_if;
        let policy = self.policy;
        let start = Arc::new(start);
        let slots = Arc::new(Semaphore::new(LIMIT));
        let counter = slots.clone();
        let dispatch =
            move |Query(params): Query<Params>,
                  axum::Extension(stop): axum::Extension<ShutdownHandle>| {
                let permit = slots.clone().try_acquire_owned();
                let start = start.clone();
                async move {
                    let Ok(_permit) = permit else {
                        return policy.retry("too many waiting requests");
                    };
                    let (wait, mut poll) = match start(params) {
                        Ok(pair) => pair,
                        Err(e) => return policy.classified(e, retry_if),
                    };
                    let deadline = Instant::now() + wait;
                    loop {
                        let Some(hold) = stop.try_hold() else {
                            return policy.retry("server stopping");
                        };
                        let expired = Instant::now() >= deadline;
                        let task = tokio::task::spawn_blocking(move || {
                            let _hold = hold;
                            (poll(expired), poll)
                        });
                        match task.await {
                            Ok((Ok(Some(out)), _)) => return policy.render(out),
                            Ok((Ok(None), next)) if !expired => poll = next,
                            Ok((Ok(None), _)) => return policy.error("request timeout"),
                            Ok((Err(e), _)) => return policy.classified(e, retry_if),
                            Err(_) => return policy.error("request task failed"),
                        }
                        let delay = deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(250));
                        tokio::select! {
                            _ = stop.cancelled() => return policy.retry("server stopping"),
                            _ = tokio::time::sleep(delay) => {}
                        }
                    }
                }
            };
        self.polls = std::mem::take(&mut self.polls).route(path, get(dispatch));
        move || LIMIT - counter.available_permits()
    }

    pub fn sandbox_get(
        &mut self,
        path: &'static str,
        handler: impl Fn(Params, Bytes, Instant) -> Ret<Output> + Send + Sync + 'static,
    ) {
        self.route(path, false, Mode::Sandbox, handler)
    }

    pub fn sandbox_post(
        &mut self,
        path: &'static str,
        handler: impl Fn(Params, Bytes, Instant) -> Ret<Output> + Send + Sync + 'static,
    ) {
        self.route(path, true, Mode::Sandbox, handler)
    }

    fn route(
        &mut self,
        path: &'static str,
        write: bool,
        mode: Mode,
        handler: impl Fn(Params, Bytes, Instant) -> Ret<Output> + Send + Sync + 'static,
    ) {
        self.endpoints.push(Endpoint {
            method: if write { "POST" } else { "GET" },
            path,
            mode: match mode {
                Mode::Query => "query",
                Mode::Sandbox => "sandbox",
                Mode::Submit => "submit",
            },
        });
        let limited = mode == Mode::Sandbox;
        let retry_if = self.retry_if;
        let policy = self.policy;
        let sandbox = self.sandbox.clone();
        let handler = Arc::new(handler);
        let dispatch = move |Query(params): Query<Params>,
                             shutdown: axum::Extension<ShutdownHandle>,
                             slots: axum::Extension<Arc<Semaphore>>,
                             ConnectInfo(peer): ConnectInfo<SocketAddr>,
                             body: Bytes| {
            let sandbox = sandbox.clone();
            let f = handler.clone();
            async move {
                let busy = || {
                    if limited {
                        policy.retry("sandbox busy")
                    } else {
                        policy.retry("server busy")
                    }
                };
                let Some(hold) = shutdown.try_hold() else {
                    return policy.retry("server stopping");
                };
                let Ok(permit) = slots.0.try_acquire_owned() else {
                    return busy();
                };
                let guard = if limited {
                    let Some(g) = sandbox.acquire(peer.ip()) else {
                        return busy();
                    };
                    Some(g)
                } else {
                    None
                };
                let deadline = Instant::now() + Duration::from_secs(if limited { 5 } else { 30 });
                let task = tokio::task::spawn_blocking(move || {
                    let _guards = (hold, permit, guard);
                    f(params, body, deadline).map(|out| policy.render(out))
                });
                let result = if limited {
                    match tokio::time::timeout_at(deadline.into(), task).await {
                        Ok(result) => result,
                        Err(_) => return policy.error("sandbox_wall_clock_timeout"),
                    }
                } else {
                    task.await
                };
                match result {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => policy.classified(e, retry_if),
                    Err(_) => policy.error("request task failed"),
                }
            }
        };
        let router = if mode == Mode::Submit {
            &mut self.submissions
        } else {
            &mut self.router
        };
        *router =
            std::mem::take(router).route(path, if write { post(dispatch) } else { get(dispatch) });
    }
}
