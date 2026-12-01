//! Spec 02 §4 (folder watch) with spec 03 §4.2 grouping, against real folders.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flexdir_core::item::{Flags, FolderChange};
use flexdir_core::location::Location;
use flexdir_core::text::WStr;
use flexdir_win::source::Found;
use flexdir_win::watch::{changes, diff, groups, poll, polls, watch, POLL};
use flexdir_win::{Cancel, Failure};
use temp::{location, TempDir};

use FolderChange::{Added, Changed, Removed, Renamed};

fn w(s: &str) -> WStr {
    WStr::from(s)
}

/// (FILE_ACTION_*, name) records of one read and the changes they make.
type Case = (Vec<(u32, &'static str)>, Vec<FolderChange>);

// A table function, not a const: `WStr` is reference-counted. The empty name of an unpaired
// side follows the C# null-to-"" mapping; how .NET pairs them is inferred, not measured.
#[rustfmt::skip]
fn actions() -> Vec<Case> {
    vec![
        (vec![(1, "new.txt")], vec![Added(w("new.txt"))]),
        (vec![(2, "gone.txt")], vec![Removed(w("gone.txt"))]),
        (vec![(3, "edit.txt")], vec![Changed(w("edit.txt"))]),
        (vec![(4, "old.txt"), (5, "new.txt")], vec![Renamed { old: w("old.txt"), new: w("new.txt") }]),
        // Derived from code: an old name not followed by its new name.
        (vec![(4, "old.txt"), (1, "x")], vec![Renamed { old: w("old.txt"), new: w("") }, Added(w("x"))]),
        (vec![(4, "old.txt")], vec![Renamed { old: w("old.txt"), new: w("") }]),
        (vec![(5, "new.txt")], vec![Renamed { old: w(""), new: w("new.txt") }]),
        // Unknown actions carry nothing the list can use.
        (vec![(9, "x")], vec![]),
    ]
}

#[test]
fn s02_4_os_actions_map_to_changes() {
    for (records, expected) in actions() {
        let records: Vec<(u32, WStr)> = records.iter().map(|&(a, n)| (a, w(n))).collect();
        assert_eq!(changes(&records), expected, "{records:?}");
    }
}

// (changes read at once, group sizes). The 64 is the spec's value, pinned here.
#[rustfmt::skip]
const GROUPS: &[(usize, &[usize])] = &[
    (0, &[]),
    (1, &[1]),
    (64, &[64]),
    (65, &[64, 1]),
    (130, &[64, 64, 2]),
];

#[test]
fn s02_4_one_read_splits_into_groups_of_64() {
    for &(n, sizes) in GROUPS {
        let read: Vec<FolderChange> = (0..n).map(|i| Added(w(&i.to_string()))).collect();
        let split = groups(read.clone());
        assert_eq!(
            split.iter().map(Vec::len).collect::<Vec<_>>(),
            sizes,
            "{n} changes"
        );
        assert_eq!(split.concat(), read, "{n} changes keep their order");
    }
}

type Start = fn(&Location, &Cancel, &mut dyn FnMut(Vec<FolderChange>)) -> Result<(), Failure>;

/// The polling watch with a short interval, so a test does not wait the real two seconds.
fn polled(
    at: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<(), Failure> {
    poll(at, Duration::from_millis(50), cancel, emit)
}

struct Watching {
    groups: Receiver<Vec<FolderChange>>,
    cancel: Cancel,
    thread: JoinHandle<Result<(), Failure>>,
    seen: Vec<FolderChange>,
}

impl Watching {
    /// Starts the watch and waits until it reports: changes before arming may be missed.
    fn start(dir: &Path) -> Watching {
        Watching::start_with(dir, watch)
    }

    fn start_with(dir: &Path, run: Start) -> Watching {
        let (tx, groups) = mpsc::channel();
        let cancel = Cancel::new();
        let (at, token) = (location(dir), cancel.clone());
        let thread = std::thread::spawn(move || {
            run(&at, &token, &mut |g| {
                let _ = tx.send(g);
            })
        });
        let mut me = Watching {
            groups,
            cancel,
            thread,
            seen: Vec::new(),
        };
        // A new probe each round: rewriting one empty file may raise nothing at all.
        let start = Instant::now();
        for n in 0.. {
            std::fs::write(dir.join(format!("__probe{n}__")), b"").unwrap();
            if me.next(Duration::from_millis(100)).is_some() {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "watch never armed"
            );
        }
        me.seen.clear();
        me
    }

    fn next(&mut self, wait: Duration) -> Option<Vec<FolderChange>> {
        let g = self.groups.recv_timeout(wait).ok()?;
        assert!(!g.is_empty() && g.len() <= 64, "group of {}", g.len());
        self.seen.extend(g.iter().cloned());
        Some(g)
    }

    fn until(&mut self, done: impl Fn(&[FolderChange]) -> bool) {
        let start = Instant::now();
        while !done(&self.seen) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "never saw it; saw {:?}",
                self.seen
            );
            self.next(Duration::from_millis(100));
        }
    }

    /// Cancels and asserts the watch thread ends promptly and quietly.
    fn stop(self) -> Vec<FolderChange> {
        self.cancel.cancel();
        let start = Instant::now();
        while !self.thread.is_finished() {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "watch did not end on cancel"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(self.thread.join().expect("no panic"), Ok(()));
        self.seen
    }
}

#[test]
fn s02_4_create_comes_as_added() {
    let dir = TempDir::new("watch-add");
    let mut w0 = Watching::start(dir.path());
    std::fs::write(dir.path().join("새 파일.txt"), b"").unwrap();
    w0.until(|c| c.contains(&Added(w("새 파일.txt"))));
    w0.stop();
}

#[test]
fn s02_4_delete_comes_as_removed() {
    let dir = TempDir::new("watch-remove");
    std::fs::write(dir.path().join("gone.txt"), b"").unwrap();
    let mut w0 = Watching::start(dir.path());
    std::fs::remove_file(dir.path().join("gone.txt")).unwrap();
    w0.until(|c| c.contains(&Removed(w("gone.txt"))));
    w0.stop();
}

#[test]
fn s02_4_rename_comes_as_one_renamed_with_both_names() {
    let dir = TempDir::new("watch-rename");
    std::fs::write(dir.path().join("old.txt"), b"").unwrap();
    let mut w0 = Watching::start(dir.path());
    std::fs::rename(dir.path().join("old.txt"), dir.path().join("new.txt")).unwrap();
    w0.until(|c| {
        c.contains(&Renamed {
            old: w("old.txt"),
            new: w("new.txt"),
        })
    });
    let seen = w0.stop();
    assert!(!seen.contains(&Removed(w("old.txt"))), "{seen:?}");
}

#[test]
fn s02_4_a_content_write_comes_as_changed() {
    let dir = TempDir::new("watch-change");
    std::fs::write(dir.path().join("edit.txt"), b"a").unwrap();
    let mut w0 = Watching::start(dir.path());
    std::fs::write(dir.path().join("edit.txt"), b"longer content").unwrap();
    w0.until(|c| c.contains(&Changed(w("edit.txt"))));
    w0.stop();
}

#[test]
fn s02_4_a_hundred_files_all_arrive_in_groups_of_at_most_64() {
    let dir = TempDir::new("watch-100");
    let mut w0 = Watching::start(dir.path());
    for i in 0..100 {
        std::fs::write(dir.path().join(format!("f{i:03}.txt")), b"").unwrap();
    }
    w0.until(|c| (0..100).all(|i| c.contains(&Added(w(&format!("f{i:03}.txt"))))));
    w0.stop();
}

#[test]
fn s02_4_changes_inside_a_subfolder_are_not_reported() {
    let dir = TempDir::new("watch-sub");
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let mut w0 = Watching::start(dir.path());
    std::fs::write(dir.path().join("sub").join("inner.txt"), b"").unwrap();
    std::fs::write(dir.path().join("marker.txt"), b"").unwrap();
    w0.until(|c| c.contains(&Added(w("marker.txt"))));
    let seen = w0.stop();
    assert!(
        !seen
            .iter()
            .any(|c| matches!(c, Added(n) if n.to_display().contains("inner"))),
        "{seen:?}"
    );
}

#[test]
fn s02_4_a_cancelled_token_ends_at_once_with_nothing() {
    let dir = TempDir::new("watch-precancel");
    let cancel = Cancel::new();
    cancel.cancel();
    let mut got = Vec::new();
    assert_eq!(
        watch(&dir.location(), &cancel, &mut |g| got.push(g)),
        Ok(())
    );
    assert!(got.is_empty());
}

#[test]
fn s02_4_a_deleted_watch_folder_reports_overflow_and_ends_on_cancel() {
    let dir = TempDir::new("watch-vanish");
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let mut w0 = Watching::start(&target);
    std::fs::remove_dir_all(&target).unwrap();
    w0.until(|c| c.contains(&FolderChange::Overflow));
    // A dead handle must not be re-armed into an overflow storm.
    std::thread::sleep(Duration::from_millis(300));
    while w0.next(Duration::from_millis(50)).is_some() {}
    let overflows = w0
        .seen
        .iter()
        .filter(|c| **c == FolderChange::Overflow)
        .count();
    assert_eq!(overflows, 1, "{:?}", w0.seen);
    w0.stop();
}

#[test]
fn s02_4_a_missing_folder_fails_to_start() {
    let dir = TempDir::new("watch-missing");
    let missing: Location = location(&dir.path().join("nowhere"));
    let r = watch(&missing, &Cancel::new(), &mut |_| {});
    assert!(
        matches!(r, Err(Failure::Location { code, .. }) if code != 0),
        "{r:?}"
    );
}

fn found(name: &str, size: i64, modified: i64) -> Found {
    Found {
        name: w(name),
        size,
        modified: Some(flexdir_core::item::UtcTicks(modified)),
        flags: Flags::from_win32(0),
    }
}

#[test]
fn s02_4_only_a_folder_that_cannot_notify_is_polled() {
    // WSL's 9P share answers ERROR_INVALID_FUNCTION to every change-notification call.
    assert!(polls(1));
    for code in [2, 3, 5, 53, 64, 87] {
        assert!(!polls(code), "{code}");
    }
    assert_eq!(POLL, Duration::from_secs(2));
}

#[test]
fn s02_4_two_readings_compare_to_changes() {
    let a = found("a.txt", 1, 10);
    #[rustfmt::skip]
    let cases: Vec<(Vec<Found>, Vec<Found>, Vec<FolderChange>)> = vec![
        (vec![a.clone()], vec![a.clone()], vec![]),
        (vec![], vec![a.clone()], vec![Added(w("a.txt"))]),
        (vec![a.clone()], vec![], vec![Removed(w("a.txt"))]),
        (vec![a.clone()], vec![found("a.txt", 2, 10)], vec![Changed(w("a.txt"))]),
        (vec![a.clone()], vec![found("a.txt", 1, 11)], vec![Changed(w("a.txt"))]),
        // 9P keeps names that differ only in case apart, so they are two entries.
        (vec![a.clone()], vec![found("A.txt", 1, 10)], vec![Removed(w("a.txt")), Added(w("A.txt"))]),
    ];
    for (before, after, expected) in cases {
        assert_eq!(diff(&before, &after), expected, "{before:?} -> {after:?}");
    }
}

#[test]
fn s02_4_a_polled_folder_reports_create_write_and_delete() {
    let dir = TempDir::new("poll-cycle");
    let mut w0 = Watching::start_with(dir.path(), polled);
    std::fs::write(dir.path().join("a.tgz"), b"").unwrap();
    w0.until(|c| c.contains(&Added(w("a.tgz"))));
    std::fs::write(dir.path().join("a.tgz"), b"longer content").unwrap();
    w0.until(|c| c.contains(&Changed(w("a.tgz"))));
    std::fs::remove_file(dir.path().join("a.tgz")).unwrap();
    w0.until(|c| c.contains(&Removed(w("a.tgz"))));
    w0.stop();
}

#[test]
fn s02_4_a_polled_folder_reports_nothing_while_nothing_changes() {
    let dir = TempDir::new("poll-quiet");
    std::fs::write(dir.path().join("still.txt"), b"x").unwrap();
    let mut w0 = Watching::start_with(dir.path(), polled);
    std::thread::sleep(Duration::from_millis(300));
    while w0.next(Duration::from_millis(50)).is_some() {}
    assert_eq!(w0.stop(), Vec::<FolderChange>::new());
}

#[test]
fn s02_4_a_cancelled_poll_ends_at_once_with_nothing() {
    let dir = TempDir::new("poll-precancel");
    let cancel = Cancel::new();
    cancel.cancel();
    let mut got = Vec::new();
    assert_eq!(
        poll(&dir.location(), POLL, &cancel, &mut |g| got.push(g)),
        Ok(())
    );
    assert!(got.is_empty());
}

#[test]
fn s02_4_a_poll_of_a_missing_folder_fails_to_start() {
    let dir = TempDir::new("poll-missing");
    let missing: Location = location(&dir.path().join("nowhere"));
    let r = poll(&missing, POLL, &Cancel::new(), &mut |_| {});
    assert!(
        matches!(r, Err(Failure::Location { code, .. }) if code != 0),
        "{r:?}"
    );
}

#[test]
fn s02_4_a_deleted_polled_folder_reports_one_overflow() {
    let dir = TempDir::new("poll-vanish");
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let mut w0 = Watching::start_with(&target, polled);
    std::fs::remove_dir_all(&target).unwrap();
    w0.until(|c| c.contains(&FolderChange::Overflow));
    std::thread::sleep(Duration::from_millis(300));
    while w0.next(Duration::from_millis(50)).is_some() {}
    let overflows = w0
        .seen
        .iter()
        .filter(|c| **c == FolderChange::Overflow)
        .count();
    assert_eq!(overflows, 1, "{:?}", w0.seen);
    w0.stop();
}
