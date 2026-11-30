//! Spec 07 §4: walking a tree under the temp directory, many folders at once.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/temp.rs"]
mod temp;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use flexdir_core::error::ErrorKind;
use flexdir_core::location::Location;
use flexdir_core::search::Query;
use flexdir_win::source::walk::{walk, Counts, Hit, Walk};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(20);

struct Run {
    batches: Vec<Vec<Hit>>,
    end: Result<Counts, Halt>,
}

impl Run {
    fn hits(&self) -> Vec<&Hit> {
        self.batches.iter().flatten().collect()
    }
    /// Full paths of every hit, sorted, as the OS spells them.
    fn paths(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.hits().iter().map(|h| path_of(h)).collect();
        out.sort();
        out
    }
}

fn path_of(hit: &Hit) -> PathBuf {
    let folder = String::from_utf16_lossy(hit.folder.display().units());
    Path::new(&folder).join(String::from_utf16_lossy(hit.found.name.units()))
}

fn run_with(
    start: Location,
    text: &str,
    show_hidden: bool,
    cancel: Cancel,
    mut during: impl FnMut(usize, &Cancel) + Send + 'static,
) -> Run {
    let query = Query::parse(text, false).expect("query");
    within(LIMIT, move || {
        let mut batches = Vec::new();
        let walk_cancel = cancel.clone();
        let end = walk(
            &Walk {
                start: &start,
                query: &query,
                show_hidden,
                threads: 4,
            },
            &walk_cancel,
            &mut |batch, _| {
                batches.push(batch);
                during(batches.len(), &cancel);
            },
        );
        Run { batches, end }
    })
}

fn run(start: Location, text: &str, show_hidden: bool) -> Run {
    run_with(start, text, show_hidden, Cancel::new(), |_, _| {})
}

fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"").unwrap();
}

fn ok(cmd: &mut Command) {
    let out = cmd.output().expect("run");
    assert!(out.status.success(), "{cmd:?}: {out:?}");
}

#[test]
fn s07_4_2_shallow_folders_are_read_first() {
    // Two deep branches with a hit at every level: one reader reaches no level before it has
    // read every folder above it.
    let dir = TempDir::new("shallow-first");
    for branch in ["a", "b", "c"] {
        let mut at = dir.path().to_path_buf();
        for level in 1..=6 {
            at = at.join(format!("{branch}{level}"));
            touch(&at.join(format!("n{level}.txt")));
        }
    }
    let start = dir.location();
    let query = Query::parse("n", false).expect("query");
    let order = within(LIMIT, move || {
        let mut order = Vec::new();
        walk(
            &Walk {
                start: &start,
                query: &query,
                show_hidden: false,
                threads: 1,
            },
            &Cancel::new(),
            &mut |batch, _| order.extend(batch.iter().map(|h| h.found.name.to_display())),
        )
        .expect("ends");
        order
    });
    let levels: Vec<u32> = order.iter().map(|n| n[1..2].parse().unwrap()).collect();
    assert_eq!(levels.len(), 18);
    assert!(levels.is_sorted(), "{order:?}");
}

#[test]
fn s07_4_1_every_depth_but_not_the_start_folder() {
    // The start folder's own name matches; it must not be a hit.
    let dir = TempDir::new("target-start");
    let deep: PathBuf = ["a", "b", "c", "d", "e", "f", "g", "h"].iter().collect();
    touch(&dir.path().join("target.txt"));
    touch(&dir.path().join(&deep).join("target.txt"));
    touch(&dir.path().join(&deep).join("other.txt"));
    let r = run(dir.location(), "target", false);
    assert_eq!(
        r.paths(),
        vec![
            dir.path().join(&deep).join("target.txt"),
            dir.path().join("target.txt"),
        ]
    );
    let counts = r.end.expect("ends");
    assert_eq!(counts.found, 2);
    assert_eq!(counts.folders, 9, "the start folder and a..h");
    assert_eq!(counts.skipped, 0);
}

#[test]
fn s07_4_1_matching_folders_are_hits_and_are_entered() {
    let dir = TempDir::new("folders");
    touch(&dir.path().join("src").join("deep").join("src.rs"));
    let r = run(dir.location(), "src", false);
    assert_eq!(
        r.paths(),
        vec![
            dir.path().join("src"),
            dir.path().join("src").join("deep").join("src.rs"),
        ]
    );
}

#[test]
fn s07_5_1_each_hit_keeps_its_own_folder() {
    let dir = TempDir::new("same-name");
    for sub in ["one", "two", "two/three"] {
        touch(&dir.path().join(sub).join("same.txt"));
    }
    let r = run(dir.location(), "same.txt", false);
    assert_eq!(
        r.paths(),
        vec![
            dir.path().join("one").join("same.txt"),
            dir.path().join("two").join("same.txt"),
            dir.path().join("two").join("three").join("same.txt"),
        ]
    );
}

#[test]
fn s07_4_1_hidden_folders_follow_the_setting() {
    let dir = TempDir::new("hidden");
    let secret = dir.path().join("secret-match");
    touch(&secret.join("match.txt"));
    touch(&dir.path().join("hidden-match.txt"));
    ok(Command::new("attrib").arg("+h").arg(&secret));
    ok(Command::new("attrib")
        .arg("+h")
        .arg(dir.path().join("hidden-match.txt")));

    let off = run(dir.location(), "match", false);
    assert_eq!(off.paths(), Vec::<PathBuf>::new());
    assert_eq!(
        off.end.expect("ends").folders,
        1,
        "the hidden one is not read"
    );

    let on = run(dir.location(), "match", true);
    assert_eq!(
        on.paths(),
        vec![
            dir.path().join("hidden-match.txt"),
            secret.clone(),
            secret.join("match.txt"),
        ]
    );
}

#[test]
fn s07_4_1_junctions_are_hits_but_not_entered() {
    let dir = TempDir::new("junction");
    touch(&dir.path().join("sub").join("loop-target.txt"));
    // A junction back to its own ancestor: following it would never end.
    ok(Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(dir.path().join("sub").join("loop"))
        .arg(dir.path()));
    let r = run(dir.location(), "loop", false);
    assert_eq!(
        r.paths(),
        vec![
            dir.path().join("sub").join("loop"),
            dir.path().join("sub").join("loop-target.txt"),
        ]
    );
    assert_eq!(r.end.expect("ends").folders, 2);
}

#[test]
fn s07_4_1_unreadable_folders_are_counted_and_skipped() {
    let dir = TempDir::new("denied");
    let locked = dir.path().join("locked-match");
    touch(&locked.join("inside-match.txt"));
    let icacls = |args: [&str; 2]| ok(Command::new("icacls").arg(&locked).args(args));
    icacls(["/deny", "*S-1-1-0:(RD)"]);
    let r = run(dir.location(), "match", false);
    icacls(["/remove:d", "*S-1-1-0"]);
    assert_eq!(
        r.paths(),
        vec![locked.clone()],
        "its name was read in the parent"
    );
    let counts = r.end.expect("ends");
    assert_eq!((counts.folders, counts.skipped), (1, 1));
}

#[test]
fn s07_4_3_the_first_hit_comes_alone() {
    let dir = TempDir::new("first");
    for i in 0..600 {
        touch(&dir.path().join(format!("hit-{i:03}.txt")));
    }
    let r = run(dir.location(), "hit", false);
    assert_eq!(r.batches.first().map(Vec::len), Some(1));
    assert!(r.batches.iter().all(|b| b.len() <= 256));
    assert_eq!(r.hits().len(), 600);
    assert_eq!(r.end.expect("ends").found, 600);
}

#[test]
fn s07_4_4_cancel_before_start_emits_nothing() {
    let dir = TempDir::new("cancel-before");
    touch(&dir.path().join("hit.txt"));
    let cancel = Cancel::new();
    cancel.cancel();
    let r = run_with(dir.location(), "hit", false, cancel, |_, _| {});
    assert!(r.batches.is_empty());
    assert!(matches!(r.end, Err(Halt::Cancelled)));
}

#[test]
fn s07_4_4_nothing_is_emitted_after_a_cancel() {
    let dir = TempDir::new("cancel-during");
    for i in 0..200 {
        touch(&dir.path().join(format!("d{i:03}")).join("hit.txt"));
    }
    let r = run_with(
        dir.location(),
        "hit",
        false,
        Cancel::new(),
        |seen, cancel| {
            if seen == 1 {
                cancel.cancel();
            }
        },
    );
    assert_eq!(r.batches.len(), 1, "the cancel lands inside the first emit");
    assert!(matches!(r.end, Err(Halt::Cancelled)));
}

#[test]
fn s07_4_1_a_missing_start_folder_fails() {
    let dir = TempDir::new("missing");
    let gone = dir.path().join("gone");
    let r = run(location(&gone), "x", false);
    assert!(r.batches.is_empty());
    assert!(matches!(
        r.end,
        Err(Halt::Failed(Failure::Location {
            kind: ErrorKind::NotFound,
            ..
        }))
    ));
}
