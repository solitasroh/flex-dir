//! Spec 08 §2, §3, §5: a folder's repository read in-process. The repositories are made with the
//! git program under the temp directory; the code under test never runs it.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use flexdir_core::git::{GitChanges, GitHead, RowMark};
use flexdir_core::item::FolderChange;
use flexdir_core::text::WStr;
use flexdir_win::git::{read, touches_head, Outcome};
use flexdir_win::watch::watch_tree;
use flexdir_win::{Cancel, Halt};
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(20);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir, args);
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn git_command(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "core.autocrlf=false",
        ])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .output()
        .expect("git runs")
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A repository with one commit of `a.txt`, `b.txt`, `gone.txt`, `old.txt` and `sub/keep.txt`.
fn repo(test: &str) -> TempDir {
    let dir = TempDir::new(test);
    git(dir.path(), &["init", "-q"]);
    for name in ["a.txt", "b.txt", "gone.txt", "old.txt", "sub/keep.txt"] {
        write(&dir.path().join(name), name);
    }
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "one"]);
    dir
}

/// The counts of a read that finished.
fn counts(out: &Result<Outcome, Halt>) -> GitChanges {
    match out {
        Ok(Outcome::Changes(Some(status))) => status.changes,
        other => panic!("no counts: {other:?}"),
    }
}

/// The mark of every row of a read that finished, by name, and the one for all rows.
fn marks(out: &Result<Outcome, Halt>) -> (Option<RowMark>, Vec<(String, RowMark)>) {
    let Ok(Outcome::Changes(Some(status))) = out else {
        panic!("no marks: {out:?}");
    };
    let mut rows: Vec<(String, RowMark)> = status
        .rows
        .iter()
        .map(|(name, mark)| (name.to_display(), *mark))
        .collect();
    rows.sort();
    (status.all, rows)
}

fn read_at(p: &Path, limit: Duration) -> (Vec<GitHead>, Result<Outcome, Halt>) {
    let mut heads = Vec::new();
    let out = read(&location(p), limit, &Cancel::new(), &mut |h| heads.push(h));
    (heads, out)
}

#[test]
fn s08_2_a_folder_outside_any_repository_has_none() {
    let dir = TempDir::new("no-repo");
    let (heads, out) = read_at(dir.path(), LIMIT);
    assert!(heads.is_empty());
    assert_eq!(out, Ok(Outcome::NoRepository));
}

#[test]
fn s08_3_1_a_sub_folder_finds_its_repository_and_counts_every_change_once() {
    let dir = repo("changes");
    let p = dir.path();
    write(&p.join("a.txt"), "changed");
    write(&p.join("b.txt"), "staged");
    git(p, &["add", "b.txt"]);
    write(&p.join("b.txt"), "staged, then changed again");
    std::fs::remove_file(p.join("gone.txt")).unwrap();
    git(p, &["mv", "old.txt", "new.txt"]);
    write(&p.join("fresh/one.txt"), "new");
    write(&p.join("fresh/two.txt"), "new");

    let (heads, out) = read_at(&p.join("sub"), LIMIT);
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].root, dir.location());
    assert_eq!(heads[0].git_dir, location(&p.join(".git")));
    assert_eq!(heads[0].branch, "main");
    assert!(!heads[0].detached);
    assert_eq!(heads[0].upstream, None);
    assert_eq!(
        counts(&out),
        GitChanges {
            // b.txt and the rename (new.txt) are staged.
            staged: 2,
            // a.txt, b.txt again, gone.txt.
            changed: 3,
            untracked: 2,
            conflicted: 0,
            // a, b, gone, new.txt and the two new files; b counts once.
            total: 6,
        }
    );
}

#[test]
fn s08_3_1_a_clean_repository_has_nothing_changed() {
    let dir = repo("clean");
    let (_, out) = read_at(dir.path(), LIMIT);
    assert_eq!(counts(&out), GitChanges::default());
    assert_eq!(marks(&out), (None, vec![]));
}

#[test]
fn s08_3_1_commits_ahead_of_and_behind_the_upstream_are_counted() {
    let origin = repo("origin");
    let clone = TempDir::new("clone");
    git(
        clone.path(),
        &["clone", "-q", &origin.path().display().to_string(), "."],
    );
    for n in 0..2 {
        write(&clone.path().join(format!("mine{n}.txt")), "mine");
        git(clone.path(), &["add", "-A"]);
        git(clone.path(), &["commit", "-qm", "mine"]);
    }
    write(&origin.path().join("theirs.txt"), "theirs");
    git(origin.path(), &["add", "-A"]);
    git(origin.path(), &["commit", "-qm", "theirs"]);
    git(clone.path(), &["fetch", "-q"]);

    let (heads, _) = read_at(clone.path(), LIMIT);
    let up = heads[0].upstream.as_ref().expect("an upstream");
    assert_eq!(
        (up.name.as_str(), up.ahead, up.behind),
        ("origin/main", 2, 1)
    );
}

#[test]
fn s08_3_1_a_detached_head_is_named_by_its_commit() {
    let dir = repo("detached");
    let full = git(dir.path(), &["rev-parse", "HEAD"]);
    git(dir.path(), &["checkout", "-q", "--detach"]);
    let (heads, _) = read_at(dir.path(), LIMIT);
    assert!(heads[0].detached);
    assert_eq!(heads[0].branch, full[..7]);
}

#[test]
fn s08_2_inside_dot_git_and_a_bare_repository_are_no_repository() {
    let dir = repo("dot-git");
    let (heads, out) = read_at(&dir.path().join(".git").join("refs"), LIMIT);
    assert!(heads.is_empty());
    assert_eq!(out, Ok(Outcome::NoRepository));

    let bare = TempDir::new("bare");
    git(bare.path(), &["init", "-q", "--bare"]);
    assert_eq!(read_at(bare.path(), LIMIT).1, Ok(Outcome::NoRepository));
}

#[test]
fn s08_6_3_past_the_limit_the_count_is_given_up_after_the_head() {
    let dir = repo("limit");
    let (heads, out) = read_at(dir.path(), Duration::ZERO);
    assert_eq!(heads.len(), 1, "the head is not held to the limit");
    assert_eq!(out, Ok(Outcome::Changes(None)));
}

#[test]
fn s08_6_2_a_cancelled_read_answers_nothing() {
    let dir = repo("cancel");
    let cancel = Cancel::new();
    cancel.cancel();
    let mut heads = Vec::new();
    let out = read(&location(dir.path()), LIMIT, &cancel, &mut |h| {
        heads.push(h)
    });
    assert!(heads.is_empty());
    assert_eq!(out, Err(Halt::Cancelled));
}

/// §5.1: each row of the folder gets its own mark; a folder with a change below gets a dot,
/// an untracked folder `U`, an ignored one is dimmed, a deleted file has no row.
#[test]
fn s08_5_1_the_rows_of_the_folder_are_marked() {
    let dir = repo("marks");
    let p = dir.path();
    write(&p.join(".gitignore"), "*.log\ntarget/\n");
    write(&p.join("sub/deep/inner.txt"), "tracked");
    git(p, &["add", "-A"]);
    git(p, &["commit", "-qm", "two"]);
    write(&p.join("a.txt"), "changed");
    write(&p.join("b.txt"), "staged");
    git(p, &["add", "b.txt"]);
    write(&p.join("fresh.txt"), "staged new");
    git(p, &["add", "fresh.txt"]);
    git(p, &["mv", "old.txt", "new.txt"]);
    std::fs::remove_file(p.join("gone.txt")).unwrap();
    write(&p.join("sub/deep/inner.txt"), "changed deep down");
    write(&p.join("newdir/n.txt"), "new");
    write(&p.join("newdir/more/m.txt"), "new");
    write(&p.join("u.txt"), "new");
    write(&p.join("c.log"), "ignored");
    write(&p.join("target/debug/x.o"), "ignored");

    let (_, out) = read_at(p, LIMIT);
    let rows = |list: &[(&str, RowMark)]| -> Vec<(String, RowMark)> {
        list.iter().map(|(n, m)| (n.to_string(), *m)).collect()
    };
    assert_eq!(
        marks(&out),
        (
            None,
            rows(&[
                ("a.txt", RowMark::Modified),
                ("b.txt", RowMark::Staged),
                ("c.log", RowMark::Ignored),
                ("fresh.txt", RowMark::Added),
                ("new.txt", RowMark::Renamed),
                ("newdir", RowMark::Untracked),
                ("sub", RowMark::Inside),
                ("target", RowMark::Ignored),
                ("u.txt", RowMark::Untracked),
            ])
        )
    );
    assert_eq!(
        counts(&out).untracked,
        3,
        "an untracked folder's files are counted"
    );

    let (_, out) = read_at(&p.join("sub"), LIMIT);
    assert_eq!(marks(&out), (None, rows(&[("deep", RowMark::Inside)])));
    let (_, out) = read_at(&p.join("SUB").join("Deep"), LIMIT);
    assert_eq!(
        marks(&out),
        (None, rows(&[("inner.txt", RowMark::Modified)]))
    );
    let (_, out) = read_at(&p.join("newdir"), LIMIT);
    assert_eq!(
        marks(&out),
        (
            Some(RowMark::Untracked),
            rows(&[("more", RowMark::Untracked), ("n.txt", RowMark::Untracked)])
        )
    );
    let (_, out) = read_at(&p.join("target").join("debug"), LIMIT);
    assert_eq!(marks(&out), (Some(RowMark::Ignored), vec![]));
}

/// §5.1: a file changed on both sides of a merge is a conflict.
#[test]
fn s08_5_1_a_conflict_is_marked_and_counted() {
    let dir = repo("conflict");
    let p = dir.path();
    git(p, &["checkout", "-qb", "topic"]);
    write(&p.join("a.txt"), "topic");
    git(p, &["commit", "-qam", "topic"]);
    git(p, &["checkout", "-q", "main"]);
    write(&p.join("a.txt"), "main");
    git(p, &["commit", "-qam", "main"]);
    let merge = git_command(p, &["merge", "-q", "topic"]);
    assert!(!merge.status.success(), "the merge stops on the conflict");

    let (_, out) = read_at(p, LIMIT);
    assert_eq!(
        marks(&out).1,
        vec![("a.txt".to_string(), RowMark::Conflicted)]
    );
    assert_eq!(counts(&out).conflicted, 1);
    assert_eq!(counts(&out).total, 1);
}

/// §5.1: a submodule with changes of its own gets a dot and counts as one changed path.
#[test]
fn s08_5_1_a_submodule_with_changes_gets_a_dot() {
    let inner = repo("inner");
    let dir = repo("outer");
    let p = dir.path();
    git(
        p,
        &[
            "submodule",
            "add",
            "-q",
            &inner.path().display().to_string(),
            "mods/inner",
        ],
    );
    git(p, &["commit", "-qm", "sub"]);
    write(&p.join("mods/inner/a.txt"), "changed inside");

    let (_, out) = read_at(p, LIMIT);
    assert_eq!(marks(&out).1, vec![("mods".to_string(), RowMark::Inside)]);
    assert_eq!(counts(&out).total, 1);
    let (_, out) = read_at(&p.join("mods"), LIMIT);
    assert_eq!(marks(&out).1, vec![("inner".to_string(), RowMark::Inside)]);
}

fn w(s: &str) -> WStr {
    WStr::from_units(&s.encode_utf16().collect::<Vec<_>>())
}

/// §6.1: the head, the index and refs count; objects, logs and locks alone do not.
#[test]
fn s08_6_1_what_in_git_counts_as_a_change_of_the_status() {
    let one = |c: FolderChange| touches_head(&[c]);
    assert!(one(FolderChange::Changed(w("HEAD"))));
    assert!(one(FolderChange::Changed(w("index"))));
    assert!(one(FolderChange::Changed(w("packed-refs"))));
    assert!(one(FolderChange::Added(w("refs\\heads\\topic"))));
    assert!(one(FolderChange::Renamed {
        old: w("index.lock"),
        new: w("index"),
    }));
    assert!(one(FolderChange::Overflow));
    assert!(!one(FolderChange::Added(w("objects\\ab\\cdef"))));
    assert!(!one(FolderChange::Changed(w("logs\\HEAD"))));
    assert!(!one(FolderChange::Added(w("index.lock"))));
    assert!(!one(FolderChange::Changed(w("FETCH_HEAD"))));
    assert!(one(FolderChange::Changed(w("worktrees\\wt\\HEAD"))));
    assert!(one(FolderChange::Changed(w("worktrees\\wt\\index"))));
    assert!(!one(FolderChange::Changed(w("worktrees\\wt\\logs\\HEAD"))));
    assert!(!one(FolderChange::Changed(w("worktrees\\wt"))));
}

/// Watches `.git` on a thread; each group's verdict goes to the channel.
fn watching(
    git_dir: &Path,
) -> (
    Cancel,
    std::sync::mpsc::Receiver<bool>,
    std::thread::JoinHandle<()>,
) {
    let cancel = Cancel::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let at = location(git_dir);
    let stop = cancel.clone();
    let thread = std::thread::spawn(move || {
        let _ = watch_tree(&at, &stop, &mut |changes| {
            let _ = tx.send(touches_head(&changes));
        });
    });
    // Let the first read be armed before anything changes.
    std::thread::sleep(Duration::from_millis(200));
    (cancel, rx, thread)
}

fn touched_within(rx: &std::sync::mpsc::Receiver<bool>, wait: Duration) -> bool {
    let until = std::time::Instant::now() + wait;
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
    }
    false
}

/// §6.1: a commit made by another program shows in the `.git` folder's watch, and reading
/// the status does not touch it, so a read never sets off another.
#[test]
fn s08_6_1_a_commit_is_seen_and_reading_the_status_is_not() {
    let dir = repo("watch-git");
    let p = dir.path();
    write(&p.join("a.txt"), "changed");
    let (cancel, rx, thread) = watching(&p.join(".git"));

    let (_, out) = read_at(p, LIMIT);
    assert_eq!(counts(&out).total, 1);
    assert!(
        !touched_within(&rx, Duration::from_millis(500)),
        "reading the status writes nothing the watch counts"
    );

    git(p, &["commit", "-qam", "two"]);
    assert!(
        touched_within(&rx, Duration::from_secs(5)),
        "the commit is seen"
    );
    cancel.cancel();
    thread.join().expect("the watch ends on cancel");
}

/// §6.1: a linked work tree is watched through the shared git folder, where its branch's ref
/// and its own head and index lie, so its commit is seen.
#[test]
fn s08_6_1_a_linked_work_tree_watches_the_shared_git_folder() {
    let dir = repo("linked");
    let p = dir.path();
    let linked = TempDir::new("linked-tree");
    let tree = linked.path().join("wt");
    git(
        p,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "topic",
            &tree.display().to_string(),
        ],
    );
    let (heads, _) = read_at(&tree, LIMIT);
    assert_eq!(heads[0].branch, "topic");
    assert_eq!(heads[0].git_dir, location(&p.join(".git")));

    let (cancel, rx, thread) = watching(&p.join(".git"));
    write(&tree.join("a.txt"), "changed in the linked tree");
    git(&tree, &["commit", "-qam", "linked"]);
    assert!(
        touched_within(&rx, Duration::from_secs(5)),
        "the commit is seen"
    );
    cancel.cancel();
    thread.join().expect("the watch ends on cancel");
}
