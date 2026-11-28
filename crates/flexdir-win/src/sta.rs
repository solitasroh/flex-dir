//! N single-threaded-apartment threads draining one queue. Spec 02 §1.
//!
//! `SHGetFileInfo`, `IFileOperation`, `IContextMenu`, `ShellExecuteEx` and `IShellLink` need
//! an STA; std threads are not one until they say so. The worker count is behavior (four
//! thumbnails at once, one file operation per pane), so callers pick it, not this module.
//!
//! An apartment's thread owes its objects a message loop for as long as they live, and
//! they outlive the job that made them: files the shell's `copy` verb put on the clipboard
//! are rendered when someone pastes, by a message sent to a window of this thread, and a
//! call from another apartment arrives the same way. So a worker waiting for its next job
//! runs its thread's messages meanwhile, as a .NET STA thread does in a blocking wait.
use std::num::NonZeroUsize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{CreateSemaphoreW, ReleaseSemaphore, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
};

use crate::{Cancel, Failure, Halt, Handle};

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
    ready: Arc<Ready>,
    workers: Mutex<Vec<Worker>>,
}

/// A semaphore that counts what there is to wake for: one per queued job and, once the
/// queue has closed, one per worker. The channel's own wait would not do: a worker waits
/// for this together with its thread's messages.
struct Ready(Handle);

// SAFETY: a semaphore handle may be waited on and released from any thread.
unsafe impl Send for Ready {}
// SAFETY: as above.
unsafe impl Sync for Ready {}

impl Ready {
    fn new() -> Ready {
        // SAFETY: no name and no security attributes; the handle closes with `Handle`.
        let semaphore = unsafe { CreateSemaphoreW(None, 0, i32::MAX, None) };
        Ready(Handle(semaphore.expect("create the STA queue's semaphore")))
    }

    fn add(&self, count: usize) {
        if count > 0 {
            // SAFETY: our own open handle.
            let _ = unsafe { ReleaseSemaphore(self.0 .0, count as i32, None) };
        }
    }

    /// Takes one count, running the calling thread's messages until there is one.
    fn take(&self) {
        const MESSAGES: u32 = WAIT_OBJECT_0.0 + 1;
        loop {
            // SAFETY: one open handle; the call takes nothing else of ours.
            let woke = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&[self.0 .0]),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if woke.0 != MESSAGES {
                return;
            }
            let mut msg = MSG::default();
            // SAFETY: a local message structure; the messages are this thread's own.
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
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
        let ready = Arc::new(Ready::new());
        let workers = (0..threads.get())
            .map(|i| {
                let (jobs, ready) = (jobs.clone(), ready.clone());
                let (signal, done) = mpsc::channel();
                let handle = std::thread::Builder::new()
                    .name(format!("flex-dir shell {tag} {i}"))
                    .spawn(move || drain(&jobs, &ready, signal))
                    .expect("spawn an STA worker");
                Worker { handle, done }
            })
            .collect();
        StaPool {
            queue: Mutex::new(Some(queue)),
            ready,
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
        let queue = lock(&self.queue);
        queue
            .as_ref()
            .ok_or(Closed)?
            .send(job)
            .map_err(|_| Closed)?;
        self.ready.add(1);
        Ok(Ticket { answer, cancel })
    }

    /// Refuses new jobs, lets queued ones drain, and waits up to two seconds per worker.
    /// Calling it again does nothing.
    pub fn shutdown(&self) {
        drop(lock(&self.queue).take());
        let workers = std::mem::take(&mut *lock(&self.workers));
        // Each worker wakes once more, finds the queue closed and empty, and ends.
        self.ready.add(workers.len());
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

fn drain(jobs: &Mutex<Receiver<Job>>, ready: &Ready, _done: Sender<()>) {
    // SAFETY: first COM call on a thread this module owns, balanced below.
    let sta = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    loop {
        ready.take();
        let next = lock(jobs).try_recv();
        match next {
            Ok(job) => job(sta),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => break,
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
