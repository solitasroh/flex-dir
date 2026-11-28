//! N single-threaded-apartment threads draining one queue. Spec 02 §1.
//!
//! `SHGetFileInfo`, `IFileOperation`, `IContextMenu`, `ShellExecuteEx` and `IShellLink` need
//! an STA; std threads are not one until they say so. The worker count is behavior (four
//! thumbnails at once, one file operation per pane), so callers pick it, not this module.
use std::num::NonZeroUsize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

use crate::{Cancel, Failure, Halt};

const NOT_STA: &str = "shell 워커가 STA 로 초기화되지 않았다. SHGetFileInfo·IFileOperation·IContextMenu 는 STA 를 요구한다.";

/// Each worker gets this long to finish on shutdown. One stuck on a dead network share is
/// left behind rather than holding up process exit.
const JOIN: Duration = Duration::from_secs(2);

/// How often a waiter looks at its token while the job has not answered.
const POLL: Duration = Duration::from_millis(10);

/// The bool says whether this worker's thread really is an STA.
type Job = Box<dyn FnOnce(bool) + Send>;

pub struct StaPool {
    queue: Mutex<Option<Sender<Job>>>,
    workers: Mutex<Vec<Worker>>,
}

struct Worker {
    handle: JoinHandle<()>,
    /// Disconnects when the worker's loop has ended.
    done: Receiver<()>,
}

/// `run` after `shutdown`.
#[derive(Debug)]
pub struct Closed;

/// One job's answer. Waiting on it resolves `Cancelled` as soon as the token is cancelled,
/// whether the job is still queued or already running; a running job is not interrupted.
pub struct Ticket<T> {
    answer: Receiver<Result<T, Failure>>,
    cancel: Cancel,
}

impl StaPool {
    /// Threads are named `flex-dir shell {tag} {i}` so a debugger shows what is stuck.
    pub fn new(threads: NonZeroUsize, tag: &str) -> StaPool {
        assert!(!tag.trim().is_empty(), "an STA pool needs a tag");
        let (queue, jobs) = mpsc::channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        let workers = (0..threads.get())
            .map(|i| {
                let jobs = jobs.clone();
                let (signal, done) = mpsc::channel();
                let handle = std::thread::Builder::new()
                    .name(format!("flex-dir shell {tag} {i}"))
                    .spawn(move || drain(&jobs, signal))
                    .expect("spawn an STA worker");
                Worker { handle, done }
            })
            .collect();
        StaPool {
            queue: Mutex::new(Some(queue)),
            workers: Mutex::new(workers),
        }
    }

    pub fn run<T: Send + 'static>(
        &self,
        cancel: Cancel,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Ticket<T>, Closed> {
        let (reply, answer) = mpsc::channel();
        let token = cancel.clone();
        let job: Job = Box::new(move |sta| {
            if token.is_cancelled() {
                return;
            }
            let outcome = if sta {
                catch_unwind(AssertUnwindSafe(f)).map_err(|p| Failure::Other(panic_text(&*p)))
            } else {
                Err(Failure::Other(NOT_STA.to_string()))
            };
            let _ = reply.send(outcome);
        });
        lock(&self.queue)
            .as_ref()
            .ok_or(Closed)?
            .send(job)
            .map_err(|_| Closed)?;
        Ok(Ticket { answer, cancel })
    }

    /// Refuses new jobs, lets queued ones drain, and waits up to two seconds per worker.
    /// Calling it again does nothing.
    pub fn shutdown(&self) {
        drop(lock(&self.queue).take());
        let workers = std::mem::take(&mut *lock(&self.workers));
        for w in workers {
            if let Err(RecvTimeoutError::Disconnected) = w.done.recv_timeout(JOIN) {
                let _ = w.handle.join();
            }
        }
    }
}

impl Drop for StaPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl<T> Ticket<T> {
    pub fn wait(self) -> Result<T, Halt> {
        loop {
            if self.cancel.is_cancelled() {
                return Err(Halt::Cancelled);
            }
            match self.answer.recv_timeout(POLL) {
                Ok(_) if self.cancel.is_cancelled() => return Err(Halt::Cancelled),
                Ok(outcome) => return outcome.map_err(Halt::Failed),
                Err(RecvTimeoutError::Timeout) => {}
                // Only a job passed over for its cancelled token is dropped without answering.
                Err(RecvTimeoutError::Disconnected) => return Err(Halt::Cancelled),
            }
        }
    }
}

fn drain(jobs: &Mutex<Receiver<Job>>, _done: Sender<()>) {
    // SAFETY: first COM call on a thread this module owns, balanced below.
    let sta = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    loop {
        let job = lock(jobs).recv();
        match job {
            Ok(job) => job(sta),
            Err(_) => break,
        }
    }
    if sta {
        // SAFETY: pairs with the successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "작업이 패닉으로 끝났다".to_string())
}
