//! Runtime-independent shutdown notification and in-flight work tracking.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// Shared, one-way shutdown signal. Clones observe the same work and stop state.
#[derive(Clone, Default)]
pub struct ShutdownHandle {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    stopping: AtomicBool,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    pending: usize,
    next_waker_id: u64,
    wakers: HashMap<u64, Waker>,
}

impl ShutdownHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stop admitting work and wake all waiters. Repeated calls have no effect.
    pub fn trigger(&self) {
        let wakers = {
            let mut state = self.inner.state.lock().expect("shutdown handle");
            if self.inner.stopping.swap(true, Ordering::Release) {
                return;
            }
            std::mem::take(&mut state.wakers)
        };
        self.inner.changed.notify_all();
        for waker in wakers.into_values() {
            waker.wake();
        }
    }

    pub fn is_stopping(&self) -> bool {
        self.inner.stopping.load(Ordering::Acquire)
    }


    /// Block until shutdown is requested.
    pub fn wait(&self) {
        let state = self.inner.state.lock().expect("shutdown handle");
        drop(
            self.inner
                .changed
                .wait_while(state, |_| !self.is_stopping())
                .expect("shutdown handle"),
        );
    }

    /// Wait at most `duration` for a shutdown request; return whether it arrived.
    pub fn wait_timeout(&self, duration: Duration) -> bool {
        let state = self.inner.state.lock().expect("shutdown handle");
        let (_state, _) = self
            .inner
            .changed
            .wait_timeout_while(state, duration, |_| !self.is_stopping())
            .expect("shutdown handle");
        self.is_stopping()
    }

    /// Register work before shutdown. Dropping the guard marks the work finished.
    pub fn try_hold(&self) -> Option<HoldGuard> {
        let mut state = self.inner.state.lock().expect("shutdown handle");
        if self.is_stopping() {
            return None;
        }
        state.pending += 1;
        Some(HoldGuard {
            inner: Arc::clone(&self.inner),
        })
    }

    /// Block until shutdown is requested and every registered guard has dropped.
    pub fn wait_complete(&self) {
        let state = self.inner.state.lock().expect("shutdown handle");
        drop(
            self.inner
                .changed
                .wait_while(state, |state| !(self.is_stopping() && state.pending == 0))
                .expect("shutdown handle"),
        );
    }

    /// Await the shutdown request without blocking an executor thread.
    pub async fn cancelled(&self) {
        let id = {
            let mut state = self.inner.state.lock().expect("shutdown handle");
            let id = state.next_waker_id;
            state.next_waker_id = id.checked_add(1).expect("shutdown waiter ID exhausted");
            id
        };
        CancelFuture {
            inner: Arc::clone(&self.inner),
            id,
        }
        .await;
    }
}

/// One in-flight operation registered with a [`ShutdownHandle`].
pub struct HoldGuard {
    inner: Arc<Inner>,
}

impl Drop for HoldGuard {
    fn drop(&mut self) {
        let became_empty = {
            let mut state = self.inner.state.lock().expect("shutdown handle");
            state.pending -= 1;
            state.pending == 0
        };
        if became_empty {
            self.inner.changed.notify_all();
        }
    }
}

struct CancelFuture {
    inner: Arc<Inner>,
    id: u64,
}

impl Future for CancelFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.inner.stopping.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        let waker = cx.waker().clone();
        let previous = {
            let mut state = self.inner.state.lock().expect("shutdown handle");
            if self.inner.stopping.load(Ordering::Acquire) {
                return Poll::Ready(());
            }
            state.wakers.insert(self.id, waker)
        };
        drop(previous);
        Poll::Pending
    }
}

impl Drop for CancelFuture {
    fn drop(&mut self) {
        let waker = self
            .inner
            .state
            .lock()
            .expect("shutdown handle")
            .wakers
            .remove(&self.id);
        drop(waker);
    }
}
