//! Runs the core's `Effect::Io` on real threads and posts the replies to a mailbox the UI
//! thread empties. Plain std threads and channels; no async runtime.
//!
//! The end-reply invariant lives in `Shared::run_one`: every request answers exactly once
//! at its end unless the core cancelled it, and a panic inside a job is such an answer
//! (`End(Err(Other))`), never silence. A cancelled watch still answers `Released`.
//!
//! Staleness is not judged here. A reply that lost a race with its cancel may still be
//! posted; the reducer drops it by generation.
//!
//! Ending (spec 06 §10.2): the state files' queue runs dry first, then everything else is
//! cancelled and joined, then the shell's apartments close in the spec's order. The caller
//! lets go of the tray icon and the instance mutex after that.
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flexdir_core::command::Command;
use flexdir_core::effect::{
    CancelKey, Effect, Failure, IoReply, IoRequest, Job, Owner, Reply, Slot,
};
use flexdir_core::item::{TimeZone, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::msg::{Msg, Target, TimerId};
use flexdir_core::persist::{
    decode_favorites, decode_settings, encode_favorites, encode_settings, iso_local, perf_line,
    PerfPoint,
};
use flexdir_win::locale::LocalZone;
use flexdir_win::sta::StaPool;
use flexdir_win::update::Updater;
use flexdir_win::{
    activate, clipboard, ctxmenu, fileops, logs, network_places, shell_info, stat, storage, theme,
    thumbs, tools, wsl, Cancel, Halt,
};

use crate::panics::guarded;

mod jobs;

use jobs::{
    child_folders, drives, enumerate, follow, free_space, git_status, git_watch, is_folder,
    known_places, load_global, load_store, load_view, picture, record_usage, reread, save_global,
    save_store, save_view, search, Usage, FAVORITES_FILE, SETTINGS_FILE,
};

/// .NET ticks (100 ns since 0001-01-01) at the Unix epoch.
const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

/// How often a wait that cannot be woken looks at its cancel token.
const POLL: Duration = Duration::from_millis(25);

/// The wall clock in the core's unit.
pub fn utc_now() -> UtcTicks {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    UtcTicks(UNIX_EPOCH_TICKS + (since_epoch.as_nanos() / 100) as i64)
}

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
    /// Reads and writes of the state files run one at a time, in the order asked: a save of
    /// `view-state.json` is read-modify-write of the whole file, an open right after a save
    /// must see it, and overlapping appends to one log lose lines.
    store: Mutex<Option<Sender<Stored>>>,
    state_folder: Option<Location>,
    /// The last day `usage.log` holds, once it was read or written (spec 02 §19.6).
    usage_day: Mutex<Usage>,
    updater: Updater,
    sta: Pools,
    /// The main window, parent of the dialogs a file operation or a shell verb shows; 0
    /// until there is one.
    owner: AtomicIsize,
}

/// The shell's single-threaded apartments (spec 02 §0.2). The sizes are behavior: four
/// pictures at a time, a file operation in each of two panes, a menu that holds its worker
/// for as long as it is up.
struct Pools {
    type_names: StaPool,
    pictures: StaPool,
    file_ops: StaPool,
    clipboard: StaPool,
    activation: StaPool,
    menus: StaPool,
    network_places: StaPool,
}

impl Pools {
    fn new() -> Pools {
        let pool = |threads: usize, tag| {
            StaPool::new(NonZeroUsize::new(threads).unwrap_or(NonZeroUsize::MIN), tag)
        };
        Pools {
            type_names: pool(1, "type-names"),
            pictures: pool(4, "thumbnails"),
            file_ops: pool(2, "file operations"),
            clipboard: pool(1, "clipboard"),
            activation: pool(2, "activation"),
            menus: pool(1, "context menu"),
            network_places: pool(1, "network places"),
        }
    }

    /// In the order of spec 06 §10.2: a request still running on a later pool may yet ask
    /// an earlier one for a type name or a picture.
    fn shutdown(&self) {
        let all = [
            &self.type_names,
            &self.pictures,
            &self.file_ops,
            &self.clipboard,
            &self.activation,
            &self.menus,
            &self.network_places,
        ];
        for pool in all {
            pool.shutdown();
        }
    }
}

/// Which apartment a job runs in.
#[derive(Clone, Copy)]
enum Sta {
    Pictures,
    FileOps,
    Clipboard,
    Activation,
    Menus,
    NetworkPlaces,
}

struct Request {
    key: CancelKey,
    cancel: Cancel,
    /// On the state files' queue: it runs to its end even when the executor shuts down.
    stored: bool,
}

#[derive(Default)]
struct Live {
    next_id: u64,
    /// Requests in flight. One key can be in flight more than once (saves), hence the id.
    requests: HashMap<u64, Request>,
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
            usage_day: Mutex::new(Usage::Unread),
            updater: Updater::new(),
            sta: Pools::new(),
            owner: AtomicIsize::new(0),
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

    /// The main window's handle, once it exists.
    pub fn set_owner(&self, hwnd: isize) {
        self.shared.owner.store(hwnd, Ordering::SeqCst);
    }

    /// A line for `perf.log` about something the host itself timed, stamped now.
    pub fn record_perf(&self, point: PerfPoint, elapsed: Duration) {
        let now = utc_now();
        let at = iso_local(now, LocalZone.offset_minutes_at(now));
        let key = CancelKey {
            owner: Owner::Workspace,
            slot: Slot::Store,
            gen: 0,
        };
        self.run(key, Job::PerfRecord(perf_line(&at, point, elapsed)));
    }

    /// Everything that arrived since the last call, in order.
    pub fn take_mail(&self) -> Vec<Msg> {
        std::mem::take(&mut *lock(&self.shared.mail))
    }

    /// Waits until every read and write of the state files asked so far has ended; false
    /// when some have not after `limit`. The session's end waits here and nowhere else.
    pub fn wait_saved(&self, limit: Duration) -> bool {
        self.shared
            .wait(limit, |live| !live.requests.values().any(|r| r.stored))
    }

    /// Ends in the order of spec 06 §10.2: the update check is let go, the state files'
    /// queue runs dry, everything else is cancelled and joined, and the shell's apartments
    /// close. Each wait gets `limit`; false when one of them ran out. Nothing is taken
    /// afterwards, and a second call does nothing.
    pub fn shutdown(&self, limit: Duration) -> bool {
        let shared = &self.shared;
        shared.cancel_slot(Slot::Update);
        let saved = self.wait_saved(limit);
        shared.close();
        let joined = shared.wait(limit, |live| live.threads == 0);
        shared.sta.shutdown();
        saved && joined
    }

    /// The placement table: which function answers a job and on what kind of thread.
    fn run(&self, key: CancelKey, job: Job) {
        match job {
            Job::LoadFolderView(folder) => self.store(key, move |dir| load_view(dir, &folder)),
            Job::SaveFolderView(folder, view) => {
                self.store(key, move |dir| save_view(dir, &folder, &view))
            }
            Job::Enumerate { folder, prep } => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |cancel, emit| enumerate(&shared.sta.type_names, &folder, &prep, cancel, emit)
            }),
            Job::Search {
                start,
                query,
                show_hidden,
                prep,
            } => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |cancel, emit| {
                    let names = &shared.sta.type_names;
                    search(names, &start, &query, show_hidden, &prep, cancel, emit)
                }
            }),
            Job::Watch(folder) => self.launch(key, Cancelled::Released, {
                move |cancel, emit| follow(&folder, cancel, emit)
            }),
            Job::Stat {
                folder,
                names,
                prep,
            } => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |cancel, _| reread(&shared.sta.type_names, &folder, &names, &prep, cancel)
            }),
            Job::Compute(job) => self.launch(key, Cancelled::Nothing, move |_, _| Some(job.run())),
            Job::FreeSpace(at) => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| free_space(&at, cancel)
            }),
            Job::GitWatch(dir) => self.launch(key, Cancelled::Nothing, move |cancel, emit| {
                git_watch(&dir, cancel, emit)
            }),
            Job::Git(at) => self.launch(key, Cancelled::Nothing, {
                move |cancel, emit| git_status(&at, cancel, emit)
            }),
            Job::TypeIcon { ext, dir, px } => self.on_sta(key, Sta::Pictures, move |cancel| {
                picture(shell_info::type_icon(ext.units(), dir, px, cancel)).map(Reply::Image)
            }),
            Job::ItemIcon { at, px } => self.on_sta(key, Sta::Pictures, move |cancel| {
                picture(shell_info::item_icon(&at, px, cancel)).map(Reply::Image)
            }),
            Job::Thumbnail { at, px } => self.on_sta(key, Sta::Pictures, move |cancel| {
                let found = thumbs::thumbnail(&at, px, cancel);
                picture(found).map(|image| Reply::Thumbnail { at, image })
            }),
            Job::FileOp(op) => {
                let owner = self.shared.owner.load(Ordering::SeqCst);
                self.on_sta(key, Sta::FileOps, move |cancel| {
                    fileops::file_op(&op, owner, cancel).map(|made| match made {
                        Some(folder) => Reply::Created(folder),
                        None => Reply::End(Ok(())),
                    })
                })
            }
            Job::ClipboardSet { paths, cut } => self.on_sta(key, Sta::Clipboard, move |cancel| {
                clipboard::set(&paths, cut, cancel).map(|()| Reply::End(Ok(())))
            }),
            Job::ClipboardGet => self.on_sta(key, Sta::Clipboard, |cancel| {
                clipboard::get(cancel)
                    .map(|clipboard::Paste { paths, cut }| Reply::Paste { paths, cut })
            }),
            Job::Activate(item) => self.on_sta(key, Sta::Activation, move |cancel| {
                activate::activate(&item, cancel).map(|()| Reply::End(Ok(())))
            }),
            Job::ShellMenu {
                folder,
                names,
                screen,
                app_items,
            } => {
                let owner = self.shared.owner.load(Ordering::SeqCst);
                self.on_sta(key, Sta::Menus, move |cancel| {
                    ctxmenu::show(&folder, &names, screen, &app_items, owner, cancel)
                        .map(Reply::MenuChoice)
                })
            }
            Job::DetectTools { terminal } => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| {
                    let found = tools::detect(&terminal, cancel);
                    answered(found.map(|(editor, terminal)| Reply::Tools { editor, terminal }))
                }
            }),
            Job::Launch { exe, args, cwd } => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| {
                    let args: Vec<u16> = args.encode_utf16().collect();
                    answered(tools::launch(&exe, &args, &cwd, cancel).map(Reply::Launched))
                }
            }),
            Job::SystemTheme => self.launch(key, Cancelled::Nothing, {
                |cancel, _| answered(theme::os_is_dark(cancel).map(Reply::Bool))
            }),
            Job::KnownFolders => self.launch(key, Cancelled::Nothing, {
                |cancel, _| answered(storage::known_folders(cancel).map(known_places))
            }),
            Job::Drives => self.launch(key, Cancelled::Nothing, {
                |cancel, _| answered(storage::drives(cancel).map(drives))
            }),
            Job::NetworkPlaces => self.on_sta(key, Sta::NetworkPlaces, |cancel| {
                let found = network_places::network_places(cancel)?;
                let places = found.into_iter().map(|p| (p.label, p.at));
                Ok(Reply::Places(places.collect()))
            }),
            Job::WslDistros => self.launch(key, Cancelled::Nothing, {
                |cancel, _| answered(wsl::wsl_distros(cancel).map(Reply::Places))
            }),
            Job::TreeChildren {
                folder,
                show_hidden,
            } => self.launch(key, Cancelled::Nothing, {
                move |cancel, _| answered(child_folders(&folder, show_hidden, cancel))
            }),
            Job::IsFolder(paths) => self.launch(key, Cancelled::Nothing, move |_, _| {
                Some(Reply::Bools(paths.iter().map(|p| is_folder(p)).collect()))
            }),
            Job::Exist(paths) => self.launch(key, Cancelled::Nothing, move |_, _| {
                Some(Reply::Bools(paths.iter().map(stat::exists).collect()))
            }),
            Job::LoadSettings => self.store(key, |dir| {
                Reply::Settings(load_store(
                    dir,
                    SETTINGS_FILE,
                    decode_settings,
                    Default::default,
                ))
            }),
            Job::SaveSettings(settings) => self.store(key, move |dir| {
                save_store(dir, SETTINGS_FILE, &encode_settings(&settings))
            }),
            Job::LoadFavorites => self.store(key, |dir| {
                Reply::Favorites(load_store(dir, FAVORITES_FILE, decode_favorites, Vec::new))
            }),
            Job::SaveFavorites(list) => self.store(key, move |dir| {
                save_store(dir, FAVORITES_FILE, &encode_favorites(&list))
            }),
            Job::LoadGlobal => self.store(key, load_global),
            Job::SaveGlobal(state) => self.store(key, move |dir| save_global(dir, &state)),
            Job::UsageRecord => {
                let shared = self.shared.clone();
                self.store(key, move |dir| {
                    record_usage(dir, &mut lock(&shared.usage_day));
                    Reply::End(Ok(()))
                })
            }
            Job::PerfRecord(line) => self.store(key, move |dir| {
                if let Some(dir) = dir {
                    logs::perf(dir, &line);
                }
                Reply::End(Ok(()))
            }),
            Job::ErrorRecord(entry) => self.record_error(key, &entry),
            Job::UpdateCheck => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |cancel, _| {
                    let checked = abandonable(cancel, move |cancel| shared.updater.check(cancel));
                    answered(checked.map(Reply::Text))
                }
            }),
            Job::UpdateDownload(version) => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |cancel, _| {
                    let got = abandonable(cancel, move |cancel| {
                        shared.updater.download(&version, cancel)
                    });
                    answered(got.map(|()| Reply::End(Ok(()))))
                }
            }),
            Job::UpdateApply(version) => self.launch(key, Cancelled::Nothing, {
                let shared = self.shared.clone();
                move |_, _| Some(Reply::End(shared.apply_update(&version)))
            }),
        }
    }

    /// A job on one of the shell's apartments. The request still has a thread of its own,
    /// which waits for the apartment: a queued job sees its cancel at once, and one that
    /// panics there still answers.
    fn on_sta(
        &self,
        key: CancelKey,
        sta: Sta,
        work: impl FnOnce(&Cancel) -> Result<Reply, Halt> + Send + 'static,
    ) {
        let shared = self.shared.clone();
        self.launch(key, Cancelled::Nothing, move |cancel, _| {
            answered(shared.in_apartment(sta, cancel, work))
        });
    }

    /// A job on a thread of its own. The pool is "one thread per job in flight": a share
    /// that hangs for 42 seconds must not hold up another listing.
    fn launch(
        &self,
        key: CancelKey,
        cancelled: Cancelled,
        work: impl FnOnce(&Cancel, &mut dyn FnMut(Reply)) -> Option<Reply> + Send + 'static,
    ) {
        let Some((id, cancel)) = self.shared.register(key, false) else {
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
        let Some((id, cancel)) = self.shared.register(key, true) else {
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

    /// An `error.log` entry is on the disk before this returns, on the calling thread and
    /// not through the queue: the process that survived a panic may not live to write it
    /// later (spec 06 §11.2). Every entry is written from the UI thread, so none overlap.
    fn record_error(&self, key: CancelKey, entry: &str) {
        let Some((id, _)) = self.shared.register(key, true) else {
            return;
        };
        if let Some(dir) = &self.shared.state_folder {
            logs::error(dir, entry);
        }
        self.shared.forget(id);
        self.shared.post_reply(key, Reply::End(Ok(())));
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
    fn pool(&self, sta: Sta) -> &StaPool {
        match sta {
            Sta::Pictures => &self.sta.pictures,
            Sta::FileOps => &self.sta.file_ops,
            Sta::Clipboard => &self.sta.clipboard,
            Sta::Activation => &self.sta.activation,
            Sta::Menus => &self.sta.menus,
            Sta::NetworkPlaces => &self.sta.network_places,
        }
    }

    /// Runs `work` on a worker of that apartment and waits for it, or for the cancel.
    fn in_apartment<T: Send + 'static>(
        &self,
        sta: Sta,
        cancel: &Cancel,
        work: impl FnOnce(&Cancel) -> Result<T, Halt> + Send + 'static,
    ) -> Result<T, Halt> {
        apartment(self.pool(sta), cancel, work)
    }

    /// Saves already asked for still run: the store's queue is closed, not emptied.
    fn close(&self) {
        {
            let mut live = lock(&self.live);
            live.closed = true;
            for request in live.requests.values().filter(|r| !r.stored) {
                request.cancel.cancel();
            }
        }
        self.lifetime.cancel();
        lock(&self.store).take();
    }

    /// Waits until `done` holds, looking again whenever a request or a thread ends.
    fn wait(&self, limit: Duration, done: impl Fn(&Live) -> bool) -> bool {
        let deadline = Instant::now() + limit;
        let mut live = lock(&self.live);
        while !done(&live) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            live = self
                .ended
                .wait_timeout(live, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        true
    }

    fn cancel_slot(&self, slot: Slot) {
        let live = lock(&self.live);
        for request in live.requests.values().filter(|r| r.key.slot == slot) {
            request.cancel.cancel();
        }
    }

    /// Velopack's updater is started and told to wait for this process; the app then ends
    /// the way `완전 종료` ends it, so the state is saved and the tray icon taken down before
    /// the new version starts. Velopack's own "apply and restart" is the same start followed
    /// by `exit(0)`, which would skip both.
    fn apply_update(&self, version: &str) -> Result<(), Failure> {
        self.updater.apply_after_exit(version).map_err(failure)?;
        self.post(Msg::Command {
            cmd: Command::Quit,
            target: Target::Active,
        });
        Ok(())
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
    fn register(&self, key: CancelKey, stored: bool) -> Option<(u64, Cancel)> {
        let mut live = lock(&self.live);
        if live.closed {
            return None;
        }
        if key.slot.replaces() {
            live.requests.retain(|_, r| {
                let replaced = r.key.owner == key.owner && r.key.slot == key.slot;
                if replaced {
                    r.cancel.cancel();
                }
                !replaced
            });
        }
        let id = live.next_id;
        live.next_id += 1;
        let cancel = Cancel::new();
        let request = Request {
            key,
            cancel: cancel.clone(),
            stored,
        };
        live.requests.insert(id, request);
        Some((id, cancel))
    }

    fn forget(&self, id: u64) {
        lock(&self.live).requests.remove(&id);
        self.ended.notify_all();
    }

    fn cancel(&self, key: CancelKey) {
        let live = lock(&self.live);
        for request in live.requests.values().filter(|r| r.key == key) {
            request.cancel.cancel();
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

/// The one reply of a call that answers once.
fn answered(result: Result<Reply, Halt>) -> Option<Reply> {
    result.map_or_else(ended, Some)
}

fn apartment<T: Send + 'static>(
    pool: &StaPool,
    cancel: &Cancel,
    work: impl FnOnce(&Cancel) -> Result<T, Halt> + Send + 'static,
) -> Result<T, Halt> {
    let token = cancel.clone();
    let ticket = pool
        .run(cancel.clone(), move || work(&token))
        .map_err(|_closed| Halt::Failed(flexdir_win::Failure::Other("종료하는 중입니다".into())))?;
    ticket.wait()?
}

/// Runs `work` on a thread nobody joins and waits for it or for the cancel. For calls that
/// take no cancel and may sit in the network (Velopack's): ending the app must not wait for
/// them, and what they answer after a cancel is dropped.
fn abandonable<T: Send + 'static>(
    cancel: &Cancel,
    work: impl FnOnce(&Cancel) -> Result<T, Halt> + Send + 'static,
) -> Result<T, Halt> {
    let (done, answer) = mpsc::channel();
    let token = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name("flex-dir update".into())
        .spawn(move || {
            let _ = done.send(work(&token));
        });
    spawned.map_err(|e| Halt::Failed(flexdir_win::Failure::Other(e.to_string())))?;
    loop {
        match answer.recv_timeout(POLL) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => cancel.check()?,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let what = "업데이트 작업이 끝나지 못했습니다".to_string();
                return Err(Halt::Failed(flexdir_win::Failure::Other(what)));
            }
        }
    }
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
        assert!(h.status_bar().error);
        assert!(!h.status().contains("읽는 중"), "{}", h.status());
        assert!(exec.shutdown(LIMIT));
    }

    /// Spec 02 §0.2: the names a debugger shows.
    #[test]
    fn the_shells_apartments_have_the_names_of_the_spec() {
        let (exec, _, _) = exec();
        let sta = &exec.shared.sta;
        #[rustfmt::skip]
        let table = [
            (&sta.type_names,     "flex-dir shell type-names ",      1),
            (&sta.pictures,       "flex-dir shell thumbnails ",      4),
            (&sta.file_ops,       "flex-dir shell file operations ", 2),
            (&sta.clipboard,      "flex-dir shell clipboard ",       1),
            (&sta.activation,     "flex-dir shell activation ",      2),
            (&sta.menus,          "flex-dir shell context menu ",    1),
            (&sta.network_places, "flex-dir shell network places ",  1),
        ];
        for (pool, prefix, size) in table {
            let named = pool.run(flexdir_win::Cancel::new(), || {
                std::thread::current().name().map(str::to_owned)
            });
            let name = named.expect("open").wait().expect("ran").expect("named");
            let index = name
                .strip_prefix(prefix)
                .and_then(|i| i.parse::<usize>().ok());
            assert!(
                index.is_some_and(|i| i < size),
                "{name} is not {prefix}0..{size}"
            );
        }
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
