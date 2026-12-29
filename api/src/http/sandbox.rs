//! Limit concurrent sandbox calls globally and per peer.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

// A timed-out blocking call keeps its slot until the actual trial exits.
#[derive(Default)]
pub(super) struct Sandbox(Mutex<Vec<IpAddr>>);
pub(super) struct Permit {
    sandbox: Arc<Sandbox>,
    ip: IpAddr,
}
impl Sandbox {
    pub(super) fn acquire(self: &Arc<Self>, ip: IpAddr) -> Option<Permit> {
        let mut active = self.0.lock().unwrap();
        if active.len() >= 8 || active.iter().filter(|&&a| a == ip).count() >= 2 {
            return None;
        }
        active.push(ip);
        Some(Permit {
            sandbox: self.clone(),
            ip,
        })
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut active = self.sandbox.0.lock().unwrap();
        if let Some(i) = active.iter().position(|&a| a == self.ip) {
            active.swap_remove(i);
        }
    }
}
