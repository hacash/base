//! HTTP transport shared by chain-specific and generic routes.
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures::future::{select, Either};
use std::sync::atomic::{AtomicUsize, Ordering};
use sys::Ret;

mod response;
pub use bytes::Bytes as Body;
pub use http::{Method, StatusCode, Uri};
pub type Response = http::Response<Body>;
pub use response::{retry, ResponsePolicy};

mod sandbox;
mod serve;
use sandbox::Sandbox;
pub use serve::{Executor, Server, ServerConfig, Service, ServiceTask};

pub use crate::{Output, Params};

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

/// Register handlers independently of the HTTP transport.
///
/// A route table cannot start a listener without an injected backend.
///
/// ```compile_fail,E0599
/// use hacash_api::http::{Routes, ServerConfig};
/// let routes = Routes::default();
/// routes.serve(ServerConfig::default(), 1024, sys::shutdown::ShutdownHandle::new());
/// ```
pub struct Routes {
    mounts: Vec<Mount>,
    aliases: Vec<ReadAlias>,
    endpoints: Vec<Endpoint>,
    response_limit: usize,
    recovery: HashMap<&'static str, &'static str>,
    versioned: Vec<&'static str>,
    retry_if: fn(&sys::Error) -> bool,
    policy: ResponsePolicy,
    handlers: HashMap<(&'static str, &'static str), Handler>,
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
            mounts: Vec::new(),
            aliases: vec![],
            response_limit: ServerConfig::default().max_size,
            endpoints: vec![],
            versioned: vec![],
            recovery: HashMap::new(),
            handlers: HashMap::new(),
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
        self.insert(path, "GET", Handler::Document(bytes));
    }

    /// Delegate an independent HTTP namespace, including its response format,
    /// to the host. A mounted prefix owns complete path segments.
    pub fn mount<F, Fut>(&mut self, prefix: &'static str, handler: F)
    where
        F: Fn(http::Request<Body>) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Response> + Send + 'static,
    {
        assert!(prefix.starts_with('/') && prefix.ends_with('/') && prefix.len() > 2);
        assert!(!prefix.starts_with("/v2/"), "reserved API namespace");
        assert!(
            self.mounts
                .iter()
                .all(|m| !prefix.starts_with(m.prefix) && !m.prefix.starts_with(prefix))
                && self
                    .handlers
                    .keys()
                    .all(|(path, _)| !path.starts_with(prefix)),
            "overlapping HTTP mount"
        );
        self.mounts.push(Mount {
            prefix,
            handle: Box::new(move |request| Box::pin(handler(request))),
        });
    }

    fn insert(&mut self, path: &'static str, method: &'static str, handler: Handler) {
        assert!(path.starts_with('/'), "invalid route path");
        assert!(
            self.mounts.iter().all(|m| !path.starts_with(m.prefix)),
            "overlapping HTTP mount"
        );
        assert!(
            self.handlers.insert((path, method), handler).is_none(),
            "duplicate route"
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
        let start = Arc::new(start);
        let slots = Arc::new(Slots::new(128));
        let counter = slots.clone();
        let handler = move |context: Context, params: Params| {
            let start = start.clone();
            let slots = slots.clone();
            let policy = context.policy;
            let retry_if = context.retry_if;
            Box::pin(async move {
                let Some(_permit) = slots.acquire() else {
                    return policy.retry("too many waiting requests");
                };
                let (wait, mut poll) = match start(params) {
                    Ok(pair) => pair,
                    Err(e) => return policy.classified(e, retry_if),
                };
                let deadline = Instant::now() + wait;
                loop {
                    let Some(hold) = context.stop.try_hold() else {
                        return policy.retry("server stopping");
                    };
                    let expired = Instant::now() >= deadline;
                    let task = context.blocking(move || {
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
                    if let Either::Left(_) = select(
                        std::pin::pin!(context.stop.cancelled()),
                        context.executor.sleep(delay),
                    )
                    .await
                    {
                        return policy.retry("server stopping");
                    }
                }
            }) as futures::future::BoxFuture<'static, Response>
        };
        self.insert(path, "GET", Handler::Poll(Arc::new(handler)));
        move || counter.active.load(Ordering::Relaxed)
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
        self.insert(
            path,
            if write { "POST" } else { "GET" },
            Handler::Call(mode, Arc::new(handler)),
        );
    }
}

type Call = Arc<dyn Fn(Params, Bytes, Instant) -> Ret<Output> + Send + Sync>;

struct Mount {
    prefix: &'static str,
    handle: Box<
        dyn Fn(http::Request<Body>) -> futures::future::BoxFuture<'static, Response> + Send + Sync,
    >,
}

enum Handler {
    Document(Body),
    Call(Mode, Call),
    Poll(
        Arc<dyn Fn(Context, Params) -> futures::future::BoxFuture<'static, Response> + Send + Sync>,
    ),
}

struct Slots {
    limit: usize,
    active: AtomicUsize,
}

impl Slots {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            active: AtomicUsize::new(0),
        }
    }

    fn acquire(self: &Arc<Self>) -> Option<Permit> {
        self.active
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < self.limit).then_some(count + 1)
            })
            .ok()?;
        Some(Permit(self.clone()))
    }
}

struct Permit(Arc<Slots>);

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Context {
    policy: ResponsePolicy,
    retry_if: fn(&sys::Error) -> bool,
    slots: Arc<Slots>,
    executor: Arc<dyn Executor>,
    stop: sys::shutdown::ShutdownHandle,
}

impl Context {
    fn blocking<T: Send + 'static>(
        &self,
        task: impl FnOnce() -> T + Send + 'static,
    ) -> futures::channel::oneshot::Receiver<T> {
        let (tx, rx) = futures::channel::oneshot::channel();
        self.executor.spawn_blocking(Box::new(move || {
            let _ = tx.send(task());
        }));
        rx
    }
}
