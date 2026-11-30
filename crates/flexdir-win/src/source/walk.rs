//! Name search down a folder tree. Spec 07 §4.
//!
//! Worker threads share one first-in-first-out queue of folders still to read, so the walk
//! goes level by level and hits near the start folder come first. Each reads a whole folder
//! through one handle and a reused buffer, tests every name, and queues the subfolders it may
//! enter.
//! The caller's thread batches the hits (the first alone, then 256 or every 0.1 s) and checks
//! the token before every emit, so nothing reaches `emit` after a cancel was seen.
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use flexdir_core::item::{visible, Entry, Flags};
use flexdir_core::location::Location;
pub use flexdir_core::search::Counts;
use flexdir_core::search::Query;
use flexdir_core::text::WStr;

use super::{fs, row_below, Found, RowPrep, BATCH};

const BACKSLASH: u16 = b'\\' as u16;
use crate::{Cancel, Failure, Halt};

/// A partial batch waits at most this long.
const FLUSH: Duration = Duration::from_millis(100);
/// With no hits, counts are still sent this often.
const PROGRESS: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(10);

/// One matching record and the folder it was read from: its path is made from that folder,
/// never from the start folder.
#[derive(Clone, Debug)]
pub struct Hit {
    pub folder: Location,
    pub found: Found,
}

pub struct Walk<'a> {
    pub start: &'a Location,
    pub query: &'a Query,
    pub show_hidden: bool,
    pub threads: usize,
}

/// Workers for a walk: one per core, at least two, at most sixteen. On a 28-core machine
/// against 20,000 folders (tests/perf_walk.rs) sixteen read fastest; more were slower.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 16))
}

/// The display rows of `hits`, keyed by their path below `start`, sorted in the batch.
pub fn rows(start: &Location, hits: Vec<Hit>, prep: &RowPrep) -> Vec<Arc<Entry>> {
    let base = start.display();
    let base = base.units();
    let mut rows: Vec<Arc<Entry>> = hits
        .into_iter()
        .map(|hit| {
            let folder = hit.folder.display();
            // Every walked folder is `start` with names appended, so `base` is its prefix.
            let rel = folder.units().get(base.len()..).unwrap_or_default();
            let rel = rel.strip_prefix(&[BACKSLASH]).unwrap_or(rel);
            let mut path = rel.to_vec();
            if !path.is_empty() {
                path.push(BACKSLASH);
            }
            path.extend_from_slice(hit.found.name.units());
            Arc::new(row_below(WStr::from(path), &hit.found, prep))
        })
        .collect();
    prep.order.sort(&mut rows);
    rows
}

/// Streams the hits under `w.start` into `emit` with the counts so far, then returns the
/// final counts. Fails only when the start folder itself cannot be read.
pub fn walk(
    w: &Walk,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<Hit>, Counts),
) -> Result<Counts, Halt> {
    cancel.check()?;
    let queue = Queue::new(w.start.clone());
    let (tx, rx) = channel();
    std::thread::scope(|scope| {
        for _ in 0..w.threads.max(1) {
            let (tx, queue) = (tx.clone(), &queue);
            let spawned = std::thread::Builder::new()
                .name("flex-dir search".into())
                .spawn_scoped(scope, move || work(w, queue, cancel, &tx));
            if let Err(e) = spawned {
                queue.stop();
                return Err(Halt::Failed(Failure::Other(e.to_string())));
            }
        }
        drop(tx);
        let end = collect(w.start, &rx, cancel, emit);
        queue.stop();
        end
    })
}

/// What a worker read from one folder.
struct Read {
    hits: Vec<Hit>,
    /// The Win32 code when the folder could not be opened or read to its end.
    failed: Option<u32>,
}

fn work(w: &Walk, queue: &Queue, cancel: &Cancel, tx: &Sender<Read>) {
    let mut buf = fs::new_buffer();
    while let Some(folder) = queue.next(cancel) {
        let (mut hits, mut subs) = (Vec::new(), Vec::new());
        let read = fs::read_folder(&folder, &mut buf, &mut |found: Found| {
            if cancel.is_cancelled() {
                return false;
            }
            if !visible(found.flags, w.show_hidden) {
                return true;
            }
            let enter =
                found.flags.contains(Flags::DIRECTORY) && !found.flags.contains(Flags::REPARSE);
            let hit = w.query.matches(found.name.units());
            if !(enter || hit) {
                return true;
            }
            // A name the core cannot address is neither shown nor entered.
            let Ok(child) = folder.child(found.name.units()) else {
                return true;
            };
            if enter {
                subs.push(child);
            }
            if hit {
                hits.push(Hit {
                    folder: folder.clone(),
                    found,
                });
            }
            true
        });
        queue.finish(subs);
        let failed = read.err();
        if tx.send(Read { hits, failed }).is_err() {
            return;
        }
    }
}

fn collect(
    start: &Location,
    rx: &Receiver<Read>,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<Hit>, Counts),
) -> Result<Counts, Halt> {
    let mut out = Out {
        emit,
        cancel,
        counts: Counts::default(),
        pending: Vec::new(),
        last: Instant::now(),
    };
    loop {
        let msg = rx.recv_timeout(POLL);
        cancel.check()?;
        match msg {
            Ok(read) => {
                match read.failed {
                    // Only the start folder is queued until it is read, so it answers first.
                    Some(code) if out.counts == Counts::default() => {
                        return Err(Halt::Failed(fs::open_failure(start, code)));
                    }
                    Some(_) => out.counts.skipped += 1,
                    None => out.counts.folders += 1,
                }
                out.pending.extend(read.hits);
                out.due()?;
            }
            Err(RecvTimeoutError::Timeout) => out.due()?,
            Err(RecvTimeoutError::Disconnected) => {
                out.drain()?;
                return Ok(out.counts);
            }
        }
    }
}

struct Out<'a> {
    emit: &'a mut dyn FnMut(Vec<Hit>, Counts),
    cancel: &'a Cancel,
    counts: Counts,
    pending: Vec<Hit>,
    last: Instant,
}

impl Out<'_> {
    fn send(&mut self, n: usize) -> Result<(), Halt> {
        self.cancel.check()?;
        let batch: Vec<Hit> = self.pending.drain(..n).collect();
        self.counts.found += batch.len() as u64;
        self.last = Instant::now();
        (self.emit)(batch, self.counts);
        Ok(())
    }

    /// The first hit goes alone; then full batches; then whatever has waited `FLUSH`.
    fn due(&mut self) -> Result<(), Halt> {
        if self.counts.found == 0 && !self.pending.is_empty() {
            self.send(1)?;
        }
        while self.pending.len() >= BATCH {
            self.send(BATCH)?;
        }
        let waited = self.last.elapsed();
        if !self.pending.is_empty() && waited >= FLUSH {
            self.send(self.pending.len())?;
        } else if self.pending.is_empty() && waited >= PROGRESS {
            self.send(0)?;
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), Halt> {
        if self.counts.found == 0 && !self.pending.is_empty() {
            self.send(1)?;
        }
        while !self.pending.is_empty() {
            self.send(self.pending.len().min(BATCH))?;
        }
        Ok(())
    }
}

/// Folders still to read, and how many workers are reading one. Empty with none busy is the end.
struct Queue {
    state: Mutex<Pending>,
    ready: Condvar,
}

struct Pending {
    folders: VecDeque<Location>,
    busy: usize,
    stopped: bool,
}

impl Queue {
    fn new(start: Location) -> Queue {
        Queue {
            state: Mutex::new(Pending {
                folders: VecDeque::from([start]),
                busy: 0,
                stopped: false,
            }),
            ready: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The next folder to read; `None` once the walk is over, stopped or cancelled.
    fn next(&self, cancel: &Cancel) -> Option<Location> {
        let mut s = self.lock();
        loop {
            if s.stopped || cancel.is_cancelled() {
                return None;
            }
            if let Some(folder) = s.folders.pop_front() {
                s.busy += 1;
                return Some(folder);
            }
            if s.busy == 0 {
                s.stopped = true;
                self.ready.notify_all();
                return None;
            }
            // Timed: a cancel does not ring this bell.
            s = self
                .ready
                .wait_timeout(s, POLL)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }

    fn finish(&self, subs: Vec<Location>) {
        let mut s = self.lock();
        s.folders.extend(subs);
        s.busy -= 1;
        self.ready.notify_all();
    }

    fn stop(&self) {
        self.lock().stopped = true;
        self.ready.notify_all();
    }
}
