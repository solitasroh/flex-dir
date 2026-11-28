//! Runs the core's `Effect::Io` on real threads and posts the replies to a mailbox the UI
//! thread empties. Plain std threads and channels; no async runtime.
//!
//! The end-reply invariant lives in `Shared::run_one`: every request answers exactly once
//! at its end unless the core cancelled it, and a panic inside a job is such an answer
//! (`End(Err(Other))`), never silence. A cancelled watch still answers `Released`.
//!
//! Staleness is not judged here. A reply that lost a race with its cancel may still be
//! posted; the reducer drops it by generation.
use std::collections::HashMap;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use flexdir_core::effect::{
    self, CancelKey, Effect, Failure, IoReply, IoRequest, Job, Reply, Slot,
};
use flexdir_core::item::{format, Entry, RowTexts};
use flexdir_core::location::Location;
use flexdir_core::msg::{Msg, TimerId};
use flexdir_core::persist::{FolderView, ViewStateDoc};
use flexdir_core::text::WStr;
use flexdir_win::locale::LocalZone;
use flexdir_win::{files, source, stat, storage, watch, Cancel, Halt};

use crate::panics::guarded;

const VIEW_STATE_FILE: &str = "view-state.json";

pub struct Exec {
    shared: Arc<Shared>,
}

/// Its threads hold the shared state, so an executor let go without `shutdown` must still
/// tell them to end.
impl Drop for Exec {
    fn drop(&mut self) {
        self.shared.close();
    }
}

struct Shared {
    mail: Mutex<Vec<Msg>>,
    /// Called when the mailbox goes from empty to non-empty, from any thread.
    wake: Box<dyn Fn() + Send + Sync>,
    live: Mutex<Live>,
    /// Signalled whenever a thread ends.
    ended: Condvar,
    /// Ends the waits that belong to no request (timers).
    lifetime: Cancel,
    /// Reads and writes of `view-state.json` run one at a time, in the order asked: a save
    /// is read-modify-write of the whole file, and an open right after a save must see it.
    store: Mutex<Option<Sender<Stored>>>,
    state_folder: Option<Location>,
}

#[derive(Default)]
struct Live {
    next_id: u64,
    /// Requests in flight. One key can be in flight more than once (saves), hence the id.
    requests: HashMap<u64, (CancelKey, Cancel)>,
    threads: usize,
    closed: bool,
}

/// What a job gets: its token, and a way to send the replies before its last one.
type Work = Box<dyn FnOnce(&Cancel, &mut dyn FnMut(Reply)) -> Option<Reply> + Send>;

struct Stored {
    id: u64,
    key: CancelKey,
    cancel: Cancel,
    work: Work,
}

/// What a cancelled request says at its end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cancelled {
    Nothing,
    /// The next open waits for the watch to have really ended (spec 03 §4.6).
    Released,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Exec {
    /// `state_folder` is where `view-state.json` lives; `None` remembers nothing.
    pub fn new(state_folder: Option<Location>, wake: impl Fn() + Send + Sync + 'static) -> Exec {
        let (queue, stored) = mpsc::channel::<Stored>();
        let shared = Arc::new(Shared {
            mail: Mutex::new(Vec::new()),
            wake: Box::new(wake),
            live: Mutex::new(Live::default()),
            ended: Condvar::new(),
            lifetime: Cancel::new(),
            store: Mutex::new(Some(queue)),
            state_folder,
        });
        let worker = shared.clone();
        let started = shared.spawn("store", move || {
            for s in stored {
                worker.run_one(s.id, s.key, &s.cancel, Cancelled::Nothing, s.work);
            }
        });
        if started.is_err() {
            // No worker: the queue's receiver is gone and `store` answers failure.
            lock(&shared.store).take();
        }
        Exec { shared }
    }

    /// The executor's lane of what a step asked for. UI actions are the bridge's.
    pub fn submit(&self, effect: Effect) {
        match effect {
            Effect::Io(IoRequest { key, job }) => self.run(key, job),
            Effect::Cancel(key) => self.shared.cancel(key),
            Effect::Timer { id, after } => self.timer(id, after),
            Effect::Ui(_) => {}
        }
    }

    /// Everything that arrived since the last call, in order.
    pub fn take_mail(&self) -> Vec<Msg> {
        std::mem::take(&mut *lock(&self.shared.mail))
    }

    /// Cancels everything but pending saves, takes no new work, and waits for the threads.
    /// False when some are still running after `limit`.
    pub fn shutdown(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let shared = &self.shared;
        shared.close();
        let mut live = lock(&shared.live);
        while live.threads > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            live = shared
                .ended
                .wait_timeout(live, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        true
    }

    /// The placement table: which function answers a job and on what kind of thread.
    fn run(&self, key: CancelKey, job: Job) {
        match job {
            Job::LoadFolderView(folder) => self.store(key, move |dir| load_view(dir, &folder)),
            Job::SaveFolderView(folder, view) => {
                self.store(key, move |dir| save_view(dir, &folder, &view))
            }
            Job::Enumerate { folder, prep } => self.launch(key, Cancelled::Nothing, {
                move |cancel, emit| enumerate(&folder, &prep, cancel, emit)
            }),
            Job::Watch(folder) => self.launch(key, Cancelled::Released, {
                move |cancel, emit| follow(&folder, cancel, emit)
            }),
            Job::Stat {
                folder,
                names,
                prep,
            } => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| reread(&folder, &names, &prep, cancel)
            }),
            Job::Compute(job) => self.launch(key, Cancelled::Nothing, move |_, _| Some(job.run())),
            Job::FreeSpace(at) => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| free_space(&at, cancel)
            }),
            // Jobs whose executor is not written yet still end, so nothing waits on them.
            _ => self.shared.post_reply(key, unsupported()),
        }
    }

    /// A job on a thread of its own. The pool is "one thread per job in flight": a share
    /// that hangs for 42 seconds must not hold up another listing.
    fn launch(
        &self,
        key: CancelKey,
        cancelled: Cancelled,
        work: impl FnOnce(&Cancel, &mut dyn FnMut(Reply)) -> Option<Reply> + Send + 'static,
    ) {
        let Some((id, cancel)) = self.shared.register(key) else {
            return;
        };
        let shared = self.shared.clone();
        let started = self.shared.spawn("io", move || {
            shared.run_one(id, key, &cancel, cancelled, Box::new(work));
        });
        if let Err(e) = started {
            self.shared.forget(id);
            self.shared.post_reply(key, failed(e.to_string()));
        }
    }

    fn store(
        &self,
        key: CancelKey,
        work: impl FnOnce(Option<&Location>) -> Reply + Send + 'static,
    ) {
        let Some((id, cancel)) = self.shared.register(key) else {
            return;
        };
        let shared = self.shared.clone();
        let work: Work = Box::new(move |_, _| Some(work(shared.state_folder.as_ref())));
        let stored = Stored {
            id,
            key,
            cancel,
            work,
        };
        let sent = match &*lock(&self.shared.store) {
            Some(queue) => queue.send(stored).is_ok(),
            None => false,
        };
        if !sent {
            self.shared.forget(id);
            self.shared
                .post_reply(key, failed("저장 작업자가 없습니다".into()));
        }
    }

    fn timer(&self, id: TimerId, after: Duration) {
        let shared = self.shared.clone();
        // A timer that cannot start is one the core never hears from; its reread waits for
        // the next refresh instead.
        let _ = self.shared.spawn("timer", move || {
            if !shared.lifetime.sleep(after) {
                shared.post(Msg::Timer(id));
            }
        });
    }
}

impl Shared {
    /// Saves already asked for still run: the store's queue is closed, not emptied.
    fn close(&self) {
        {
            let mut live = lock(&self.live);
            live.closed = true;
            for (key, cancel) in live.requests.values() {
                if key.slot != Slot::Store {
                    cancel.cancel();
                }
            }
        }
        self.lifetime.cancel();
        lock(&self.store).take();
    }

    fn post(&self, msg: Msg) {
        let was_empty = {
            let mut mail = lock(&self.mail);
            let was_empty = mail.is_empty();
            mail.push(msg);
            was_empty
        };
        if was_empty {
            (self.wake)();
        }
    }

    fn post_reply(&self, key: CancelKey, body: Reply) {
        self.post(Msg::Io(IoReply { key, body }));
    }

    /// A new request in a "latest wins" slot cancels the one before it, whatever its
    /// generation. `None` once shut down.
    fn register(&self, key: CancelKey) -> Option<(u64, Cancel)> {
        let mut live = lock(&self.live);
        if live.closed {
            return None;
        }
        if key.slot.replaces() {
            live.requests.retain(|_, (k, cancel)| {
                let replaced = k.owner == key.owner && k.slot == key.slot;
                if replaced {
                    cancel.cancel();
                }
                !replaced
            });
        }
        let id = live.next_id;
        live.next_id += 1;
        let cancel = Cancel::new();
        live.requests.insert(id, (key, cancel.clone()));
        Some((id, cancel))
    }

    fn forget(&self, id: u64) {
        lock(&self.live).requests.remove(&id);
    }

    fn cancel(&self, key: CancelKey) {
        let live = lock(&self.live);
        for (k, cancel) in live.requests.values() {
            if *k == key {
                cancel.cancel();
            }
        }
    }

    fn spawn(
        self: &Arc<Self>,
        name: &str,
        f: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<()> {
        lock(&self.live).threads += 1;
        let running = Running(self.clone());
        let spawned = std::thread::Builder::new()
            .name(format!("flex-dir {name}"))
            .spawn(move || {
                let _running = running;
                f();
            });
        // A closure that never ran was dropped with its guard, which took the count back.
        spawned.map(|_| ())
    }

    /// Runs one request to its end and says so, once.
    fn run_one(&self, id: u64, key: CancelKey, cancel: &Cancel, cancelled: Cancelled, work: Work) {
        let mut emit = |body: Reply| {
            if !cancel.is_cancelled() {
                self.post_reply(key, body);
            }
        };
        let last = match guarded(|| work(cancel, &mut emit)) {
            Ok(last) => last,
            Err(panic) => Some(failed(panic)),
        };
        self.forget(id);
        if !cancel.is_cancelled() {
            if let Some(last) = last {
                self.post_reply(key, last);
            }
        } else if cancelled == Cancelled::Released {
            self.post_reply(key, Reply::Released);
        }
    }
}

/// One running thread, counted until it ends, panics included.
struct Running(Arc<Shared>);

impl Drop for Running {
    fn drop(&mut self) {
        lock(&self.0.live).threads -= 1;
        self.0.ended.notify_all();
    }
}

fn failed(what: String) -> Reply {
    Reply::End(Err(Failure::Other(what)))
}

fn unsupported() -> Reply {
    failed("아직 지원하지 않는 작업입니다".into())
}

fn failure(f: flexdir_win::Failure) -> Failure {
    match f {
        flexdir_win::Failure::Location { kind, at, code } => Failure::Location { kind, at, code },
        flexdir_win::Failure::Other(what) => Failure::Other(what),
    }
}

/// `None` for a cancelled call: it says nothing.
fn ended(halt: Halt) -> Option<Reply> {
    match halt {
        Halt::Cancelled => None,
        Halt::Failed(f) => Some(Reply::End(Err(failure(f)))),
    }
}

/// Size and time strings as the list shows them. The type name stays empty until the shell
/// lookup that fills it exists.
fn row_texts(prep: &effect::RowPrep) -> impl Fn(&Entry) -> RowTexts + '_ {
    let blank: Arc<str> = Arc::from("");
    move |e| RowTexts {
        size: Arc::from(format::size(e.size, e.is_dir(), &prep.culture)),
        modified: Arc::from(format::modified(e.modified, &LocalZone, &prep.culture)),
        type_name: blank.clone(),
    }
}

fn enumerate(
    folder: &Location,
    prep: &effect::RowPrep,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    let texts = row_texts(prep);
    let rows = source::RowPrep {
        show_hidden: prep.show_hidden,
        order: &prep.order,
        texts: &texts,
    };
    match source::enumerate(folder, &rows, cancel, &mut |batch| {
        emit(Reply::Batch(batch))
    }) {
        Ok(()) => Some(Reply::End(Ok(()))),
        Err(halt) => ended(halt),
    }
}

/// Returns only once the watch is over: cancelled, or it could not start.
fn follow(folder: &Location, cancel: &Cancel, emit: &mut dyn FnMut(Reply)) -> Option<Reply> {
    let result = watch::watch(folder, cancel, &mut |changes| emit(Reply::Changes(changes)));
    Some(Reply::End(result.map_err(failure)))
}

fn reread(
    folder: &Location,
    names: &[WStr],
    prep: &effect::RowPrep,
    cancel: &Cancel,
) -> Option<Reply> {
    let texts = row_texts(prep);
    let rows = source::RowPrep {
        show_hidden: prep.show_hidden,
        order: &prep.order,
        texts: &texts,
    };
    match stat::stat(folder, names, &rows, cancel) {
        Ok(found) => Some(Reply::Stat(found)),
        Err(halt) => ended(halt),
    }
}

/// A volume that does not answer has no free space to show, which is not a failure.
fn free_space(at: &Location, cancel: &Cancel) -> Option<Reply> {
    match storage::free_space(at, cancel) {
        Ok(space) => Some(Reply::FreeSpace(space)),
        Err(Halt::Cancelled) => None,
        Err(Halt::Failed(_)) => Some(Reply::FreeSpace(None)),
    }
}

fn view_state_file(dir: Option<&Location>) -> Option<Location> {
    let name: Vec<u16> = VIEW_STATE_FILE.encode_utf16().collect();
    dir?.child(&name).ok()
}

fn load_view(dir: Option<&Location>, folder: &Location) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return Reply::FolderView(None);
    };
    match files::read(&file) {
        Ok(Some(bytes)) => Reply::FolderView(ViewStateDoc::parse(&bytes).folder(folder)),
        Ok(None) => Reply::FolderView(None),
        Err(f) => Reply::End(Err(failure(f))),
    }
}

/// The whole file is read again each time: other folders' records must survive the write.
fn save_view(dir: Option<&Location>, folder: &Location, view: &FolderView) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return failed("상태 폴더를 알 수 없습니다".into());
    };
    let saved = files::read(&file).and_then(|bytes| {
        let mut doc = ViewStateDoc::parse(&bytes.unwrap_or_default());
        doc.set_folder(folder, view);
        files::replace(&file, &doc.to_bytes())
    });
    Reply::End(saved.map_err(failure))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver};
    use std::sync::Arc;
    use std::time::Duration;

    use flexdir_core::effect::{CancelKey, Effect, Failure, IoReply, Owner, Reply, Slot};
    use flexdir_core::msg::Msg;
    use flexdir_core::state::TabId;
    use flexdir_core::testing::{file, Harness};

    use super::{Cancelled, Exec};

    const LIMIT: Duration = Duration::from_secs(10);

    fn exec() -> (Exec, Receiver<()>, Arc<AtomicUsize>) {
        let (tx, woke) = mpsc::channel();
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let exec = Exec::new(None, move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send(());
        });
        (exec, woke, wakes)
    }

    fn key(slot: Slot) -> CancelKey {
        CancelKey {
            owner: Owner::Tab(TabId(2)),
            slot,
            gen: 1,
        }
    }

    fn replies(exec: &Exec) -> Vec<IoReply> {
        let mail = exec.take_mail().into_iter();
        mail.filter_map(|m| match m {
            Msg::Io(reply) => Some(reply),
            _ => None,
        })
        .collect()
    }

    #[test]
    fn a_panicking_job_answers_failure_and_the_tab_stops_reading() {
        let mut h = Harness::new();
        let tab = h.active_tab();
        h.input(flexdir_core::msg::Input::AddressSubmit {
            tab,
            text: "C:\\work".into(),
        });
        let listing = h.answer_view(None);
        assert_eq!(h.status(), "항목 0개 읽는 중\u{2026}");

        let (exec, woke, _) = exec();
        exec.launch(listing, Cancelled::Nothing, |_, _| panic!("boom"));
        woke.recv_timeout(LIMIT).expect("the job answers");
        let mut mail = replies(&exec);
        assert_eq!(mail.len(), 1);
        let IoReply { key, body } = mail.remove(0);
        assert_eq!(key, listing);
        assert!(matches!(&body, Reply::End(Err(Failure::Other(what))) if what == "boom"));

        h.reply(key, body);
        assert!(h.view().status.error);
        assert!(!h.status().contains("읽는 중"), "{}", h.status());
        assert!(exec.shutdown(LIMIT));
    }

    #[test]
    fn a_cancelled_job_says_nothing_not_even_what_it_had_ready() {
        let (exec, woke, wakes) = exec();
        let (started, running) = mpsc::channel();
        exec.launch(
            key(Slot::Enumerate),
            Cancelled::Nothing,
            move |cancel, emit| {
                let _ = started.send(());
                cancel.sleep(LIMIT);
                emit(Reply::Batch(vec![file("late.txt", 1)]));
                Some(Reply::End(Ok(())))
            },
        );
        running.recv_timeout(LIMIT).expect("the job starts");
        exec.submit(Effect::Cancel(key(Slot::Enumerate)));
        assert!(exec.shutdown(LIMIT), "the cancelled job ended");
        assert!(woke.try_recv().is_err());
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
        assert!(exec.take_mail().is_empty());
    }

    #[test]
    fn a_newer_request_in_a_latest_wins_slot_cancels_the_older_one() {
        let (exec, woke, _) = exec();
        let (started, running) = mpsc::channel();
        let (stopped, cancelled) = mpsc::channel();
        exec.launch(
            key(Slot::Enumerate),
            Cancelled::Nothing,
            move |cancel, _| {
                let _ = started.send(());
                let _ = stopped.send(cancel.sleep(LIMIT));
                Some(Reply::Bool(false))
            },
        );
        running.recv_timeout(LIMIT).expect("the first job starts");
        let newer = CancelKey {
            gen: 2,
            ..key(Slot::Enumerate)
        };
        exec.launch(newer, Cancelled::Nothing, |_, _| Some(Reply::Bool(true)));
        woke.recv_timeout(LIMIT).expect("the newer job answers");
        assert_eq!(
            cancelled.recv_timeout(Duration::from_secs(2)),
            Ok(true),
            "the newer request cancelled the older one"
        );
        assert!(exec.shutdown(LIMIT));
        let mail = replies(&exec);
        assert_eq!(
            mail.len(),
            1,
            "the older job was cancelled and stayed silent"
        );
        assert_eq!(mail[0].key, newer);
    }

    #[test]
    fn requests_in_a_parallel_slot_all_answer() {
        let (exec, woke, _) = exec();
        for _ in 0..3 {
            exec.launch(key(Slot::FreeSpace), Cancelled::Nothing, |_, _| {
                Some(Reply::FreeSpace(None))
            });
        }
        let mut got = 0;
        while got < 3 {
            woke.recv_timeout(LIMIT).expect("every request answers");
            got += replies(&exec).len();
        }
        assert!(exec.shutdown(LIMIT));
    }

    #[test]
    fn the_mailbox_wakes_the_ui_thread_only_when_it_goes_from_empty_to_full() {
        let (exec, woke, wakes) = exec();
        let (halfway, paused) = mpsc::channel();
        let (resume, resumed) = mpsc::channel::<()>();
        exec.launch(key(Slot::Enumerate), Cancelled::Nothing, move |_, emit| {
            for _ in 0..50 {
                emit(Reply::Batch(Vec::new()));
            }
            let _ = halfway.send(());
            let _ = resumed.recv_timeout(LIMIT);
            for _ in 0..50 {
                emit(Reply::Batch(Vec::new()));
            }
            Some(Reply::End(Ok(())))
        });
        paused.recv_timeout(LIMIT).expect("fifty replies are in");
        assert_eq!(wakes.load(Ordering::SeqCst), 1, "fifty replies, one wake");
        woke.recv_timeout(LIMIT).expect("that wake");
        assert_eq!(exec.take_mail().len(), 50);

        resume.send(()).expect("the job waits");
        let (mut rounds, mut rest) = (1, 0);
        while rest < 51 {
            woke.recv_timeout(LIMIT)
                .expect("a reply after an emptied mailbox wakes again");
            rounds += 1;
            rest += exec.take_mail().len();
        }
        assert_eq!(wakes.load(Ordering::SeqCst), rounds);
        assert!(exec.shutdown(LIMIT));
    }
}
