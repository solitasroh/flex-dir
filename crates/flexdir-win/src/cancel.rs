//! Cancellation token: an atomic flag shared by clones. Spec 02 §0.4.
//!
//! No async runtime. Blocking code polls `is_cancelled` between OS calls; waits that must end
//! early on cancel (the SMB retry delay) use `sleep`, which a `cancel` wakes.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::Halt;

#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<Inner>);

#[derive(Debug, Default)]
struct Inner {
    flag: AtomicBool,
    gate: Mutex<()>,
    bell: Condvar,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    pub fn cancel(&self) {
        // Set under the gate so a sleeper between its check and its wait cannot miss the bell.
        let _gate = self.0.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.0.flag.store(true, Ordering::SeqCst);
        self.0.bell.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.flag.load(Ordering::SeqCst)
    }

    /// `Err(Halt::Cancelled)` once cancelled; entry points call this before any OS call.
    pub fn check(&self) -> Result<(), Halt> {
        if self.is_cancelled() {
            Err(Halt::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Waits up to `d`; true when cancelled before or during the wait.
    pub fn sleep(&self, d: Duration) -> bool {
        let deadline = Instant::now() + d;
        let mut gate = self.0.gate.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if self.is_cancelled() {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            gate = self
                .0
                .bell
                .wait_timeout(gate, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }
}
