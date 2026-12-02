//! Spec 08 §3, §6: a folder inside a git repository shows a chip on its pane's status bar.
//! The head comes first, the file count after it; an answer for a folder already left is
//! dropped.
use flexdir_core::command::Command;
use flexdir_core::effect::{Failure, Job, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::git::{GitChanges, GitChipView, GitHead, GitStatus, RowMark, Upstream};
use flexdir_core::item::FolderChange;
use flexdir_core::msg::{Input, Target};
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::text::WStr;
use flexdir_core::view::CellKind;

fn head(root: &str, branch: &str, upstream: Option<(u32, u32)>) -> GitHead {
    GitHead {
        root: loc(root),
        git_dir: loc(&format!("{root}\\.git")),
        branch: branch.into(),
        detached: false,
        upstream: upstream.map(|(ahead, behind)| Upstream {
            name: format!("origin/{branch}"),
            ahead,
            behind,
        }),
    }
}

fn changes(staged: u32, changed: u32, untracked: u32, total: u32) -> GitStatus {
    GitStatus {
        changes: GitChanges {
            staged,
            changed,
            untracked,
            conflicted: 0,
            total,
        },
        ..GitStatus::default()
    }
}

fn marked(all: Option<RowMark>, rows: &[(&str, RowMark)]) -> GitStatus {
    GitStatus {
        all,
        rows: rows
            .iter()
            .map(|(name, mark)| {
                (
                    WStr::from_units(&name.encode_utf16().collect::<Vec<_>>()),
                    *mark,
                )
            })
            .collect(),
        ..changes(0, 1, 0, 1)
    }
}

/// Each drawn row's name and mark.
fn marks(h: &Harness) -> Vec<(String, Option<RowMark>)> {
    h.cells()
        .into_iter()
        .filter(|c| c.kind == CellKind::Entry)
        .map(|c| (c.name, c.git))
        .collect()
}

fn chip(h: &Harness) -> Option<GitChipView> {
    h.status_bar().git
}

fn full(c: &GitChipView) -> String {
    let mut s = format!("{}{}", c.branch, c.arrows);
    if !c.changes.is_empty() {
        s.push(' ');
        s.push_str(&c.changes);
    }
    s
}

#[test]
fn s08_6_1_an_open_asks_for_the_repository_of_the_folder_after_the_listing() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\dev\\flex-dir\\crates", vec![file("a", 1)]);
    let fx = h.take_effects();
    assert_eq!(fx.count(tab, Slot::Git), 1);
    assert!(
        matches!(fx.job(tab, Slot::Git), Job::Git(at) if *at == loc("C:\\dev\\flex-dir\\crates"))
    );
    assert_eq!(chip(&h), None, "nothing shows before the answer");
}

#[test]
fn s08_3_1_the_head_shows_at_once_and_the_count_follows() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\dev\\flex-dir", vec![file("a", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);

    h.reply(
        key,
        Reply::GitHead(Some(head("C:\\dev\\flex-dir", "main", Some((2, 1))))),
    );
    let c = chip(&h).expect("a chip");
    assert_eq!(full(&c), "main \u{2191}2 \u{2193}1 \u{00B7} 변경 \u{2026}");
    assert!(c.tooltip.contains("변경 읽는 중"), "{}", c.tooltip);

    h.reply(key, Reply::GitChanges(Some(changes(1, 2, 1_204, 1_206))));
    let c = chip(&h).expect("a chip");
    assert_eq!(full(&c), "main \u{2191}2 \u{2193}1 \u{00B7} 변경 1,206");
    assert_eq!(
        c.tooltip,
        "브랜치 main\n\
         upstream origin/main \u{00B7} \u{2191}2 \u{2193}1\n\
         stage 됨 1 \u{00B7} 수정됨 2 \u{00B7} 새 파일 1,204 \u{00B7} 충돌 0\n\
         저장소 C:\\dev\\flex-dir"
    );
}

/// §3.1 table: what the chip's parts are for each kind of head and count.
#[test]
fn s08_3_1_parts_of_the_chip() {
    let detached = GitHead {
        detached: true,
        ..head("C:\\r", "a092587", None)
    };
    #[rustfmt::skip]
    let cases: Vec<(GitHead, Option<GitStatus>, &str)> = vec![
        (head("C:\\r", "main", Some((2, 0))), Some(changes(0, 3, 0, 3)), "main \u{2191}2 \u{00B7} 변경 3"),
        (head("C:\\r", "main", Some((0, 5))), Some(changes(0, 0, 0, 0)), "main \u{2193}5"),
        (head("C:\\r", "main", Some((0, 0))), Some(changes(1, 0, 0, 1)), "main \u{00B7} 변경 1"),
        (head("C:\\r", "topic", None),        Some(changes(0, 0, 0, 0)), "topic"),
        (detached,                             Some(changes(0, 0, 0, 0)), "a092587"),
        (head("C:\\r", "main", None),         None,                      "main \u{00B7} 변경 ?"),
    ];
    for (head, count, text) in cases {
        let mut h = Harness::new();
        let tab = h.active_tab();
        h.open("C:\\r", vec![]);
        let key = h.take_effects().io(tab, Slot::Git);
        let detached = head.detached;
        h.reply(key, Reply::GitHead(Some(head)));
        h.reply(key, Reply::GitChanges(count));
        let c = chip(&h).expect("a chip");
        assert_eq!(full(&c), text);
        let first = c.tooltip.lines().next().unwrap_or_default().to_string();
        assert_eq!(first.starts_with("커밋 "), detached, "{first}");
    }
}

#[test]
fn s08_2_a_folder_outside_a_repository_shows_no_chip() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\dev\\flex-dir", vec![]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(
        key,
        Reply::GitHead(Some(head("C:\\dev\\flex-dir", "main", None))),
    );
    h.reply(key, Reply::GitChanges(Some(changes(0, 0, 0, 0))));
    assert!(chip(&h).is_some());

    h.open("C:\\Temp", vec![]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(None));
    assert_eq!(chip(&h), None);
}

#[test]
fn s08_6_2_an_answer_for_a_folder_already_left_is_dropped() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![]);
    let for_a = h.take_effects().io(tab, Slot::Git);
    h.open("C:\\b", vec![]);
    let fx = h.take_effects();
    assert!(
        fx.cancels(tab, Slot::Git),
        "leaving the folder cancels its read"
    );
    let for_b = fx.io(tab, Slot::Git);

    h.reply(for_a, Reply::GitHead(Some(head("C:\\a", "old", None))));
    assert_eq!(chip(&h), None);
    h.reply(for_b, Reply::GitHead(Some(head("C:\\b", "new", None))));
    assert_eq!(chip(&h).map(|c| c.branch).as_deref(), Some("new"));
}

#[test]
fn s08_6_2_a_refresh_keeps_the_count_until_the_new_one_arrives() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r\\sub", vec![file("a", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(key, Reply::GitChanges(Some(changes(0, 4, 0, 4))));

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1)]);
    let again = h.take_effects().io(tab, Slot::Git);
    h.reply(again, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert_eq!(full(&chip(&h).expect("a chip")), "main \u{00B7} 변경 4");
    h.reply(again, Reply::GitChanges(Some(changes(0, 5, 0, 5))));
    assert_eq!(full(&chip(&h).expect("a chip")), "main \u{00B7} 변경 5");

    // Another repository starts over.
    h.open("C:\\other", vec![]);
    let other = h.take_effects().io(tab, Slot::Git);
    h.reply(other, Reply::GitHead(Some(head("C:\\other", "dev", None))));
    assert_eq!(
        full(&chip(&h).expect("a chip")),
        "dev \u{00B7} 변경 \u{2026}"
    );
}

#[test]
fn s08_2_a_failed_open_drops_the_chip() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));

    h.input(Input::AddressSubmit {
        tab,
        text: "E:\\locked".into(),
    });
    let en = h.answer_view(None);
    h.take_effects();
    h.reply(
        en,
        Reply::End(Err(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("E:\\locked"),
            code: 5,
        })),
    );
    assert_eq!(h.take_effects().count(tab, Slot::Git), 0);
    assert_eq!(chip(&h), None);
}

/// §5.2: a results tab's chip is its start folder's.
#[test]
fn s08_5_2_a_results_tab_asks_for_its_start_folder() {
    let mut h = Harness::new();
    h.open("C:\\r", vec![file("top.txt", 1)]);
    let origin = h.active_tab();
    h.take_effects();
    h.input(Input::SearchEdit {
        tab: origin,
        text: "top".into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let results = h.active_tab();
    let fx = h.take_effects();
    assert!(matches!(fx.job(results, Slot::Git), Job::Git(at) if *at == loc("C:\\r")));
    let key = fx.io(results, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert_eq!(chip(&h).map(|c| c.branch).as_deref(), Some("main"));
}

#[test]
fn s08_6_2_closing_the_tab_cancels_its_read() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    let second = h.active_tab();
    assert_ne!(second, tab);
    h.take_effects();
    h.close();
    assert!(h.take_effects().cancels(second, Slot::Git));
}

/// §5.1: the rows get the marks read for their folder; names match without case.
#[test]
fn s08_5_1_rows_show_the_marks_of_their_folder() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open(
        "C:\\r",
        vec![
            dir("src"),
            file("a.txt", 1),
            file("b.txt", 1),
            file("c.log", 1),
        ],
    );
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert!(
        marks(&h).iter().all(|(_, m)| m.is_none()),
        "nothing before the count"
    );
    h.reply(
        key,
        Reply::GitChanges(Some(marked(
            None,
            &[
                ("SRC", RowMark::Inside),
                ("a.txt", RowMark::Staged),
                ("a.txt", RowMark::Modified),
                ("c.log", RowMark::Ignored),
            ],
        ))),
    );
    assert_eq!(
        marks(&h),
        vec![
            ("src".into(), Some(RowMark::Inside)),
            ("a.txt".into(), Some(RowMark::Modified)),
            ("b.txt".into(), None),
            ("c.log".into(), Some(RowMark::Ignored)),
        ]
    );
    assert_eq!(RowMark::Modified.letter(), "M");
    assert_eq!(RowMark::Inside.letter(), "\u{25CF}");
    assert_eq!(RowMark::Ignored.letter(), "");
}

/// §5.1: a folder that lies in an untracked folder marks every row.
#[test]
fn s08_5_1_inside_an_untracked_folder_every_row_is_new() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r\\new", vec![file("a.txt", 1), file("b.log", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(
        key,
        Reply::GitChanges(Some(marked(
            Some(RowMark::Untracked),
            &[("b.log", RowMark::Ignored)],
        ))),
    );
    assert_eq!(
        marks(&h),
        vec![
            ("a.txt".into(), Some(RowMark::Untracked)),
            ("b.log".into(), Some(RowMark::Untracked)),
        ]
    );
}

/// The marks belong to the folder they were read for: moving to a folder of the same
/// repository keeps the count, but a row there with a marked name of the folder left gets
/// nothing until its own marks arrive.
#[test]
fn s08_5_1_marks_do_not_carry_into_another_folder_of_the_same_repository() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![dir("src"), file("a.txt", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(
        key,
        Reply::GitChanges(Some(marked(None, &[("a.txt", RowMark::Modified)]))),
    );

    h.open("C:\\r\\src", vec![file("a.txt", 1)]);
    assert_eq!(marks(&h), vec![("a.txt".into(), None)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert_eq!(marks(&h), vec![("a.txt".into(), None)]);
    assert_eq!(full(&chip(&h).expect("a chip")), "main \u{00B7} 변경 1");
    h.reply(
        key,
        Reply::GitChanges(Some(marked(None, &[("a.txt", RowMark::Added)]))),
    );
    assert_eq!(marks(&h), vec![("a.txt".into(), Some(RowMark::Added))]);
}

/// §6.2, §6.3: a refresh keeps the marks until the new ones; a read that gave up drops them.
#[test]
fn s08_6_3_a_read_that_gave_up_drops_the_marks() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![file("a.txt", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(
        key,
        Reply::GitChanges(Some(marked(None, &[("a.txt", RowMark::Modified)]))),
    );

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a.txt", 1)]);
    let again = h.take_effects().io(tab, Slot::Git);
    h.reply(again, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert_eq!(marks(&h), vec![("a.txt".into(), Some(RowMark::Modified))]);
    h.reply(again, Reply::GitChanges(None));
    assert_eq!(marks(&h), vec![("a.txt".into(), None)]);
}

/// §5.2: results rows carry no marks, whatever the start folder's read says.
#[test]
fn s08_5_2_results_rows_have_no_marks() {
    let mut h = Harness::new();
    h.open("C:\\r", vec![file("top.txt", 1)]);
    let origin = h.active_tab();
    h.take_effects();
    h.input(Input::SearchEdit {
        tab: origin,
        text: "top".into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let results = h.active_tab();
    let key = h.take_effects().io(results, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(
        key,
        Reply::GitChanges(Some(marked(None, &[("top.txt", RowMark::Modified)]))),
    );
    assert!(
        marks(&h).iter().all(|(_, m)| m.is_none()),
        "{:?}",
        marks(&h)
    );
}

/// §6.1: the first head starts the watch of the repository's `.git` folder; a re-read of the
/// same repository keeps it, and a folder outside any repository ends it.
#[test]
fn s08_6_1_the_head_starts_the_watch_of_the_git_folder() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r\\sub", vec![file("a", 1)]);
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::GitWatch), Job::GitWatch(at) if *at == loc("C:\\r\\.git")));
    h.reply(key, Reply::GitChanges(Some(changes(0, 1, 0, 1))));

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1)]);
    let fx = h.take_effects();
    assert!(
        fx.cancels(tab, Slot::GitWatch),
        "a new open drops the old watch"
    );
    let again = fx.io(tab, Slot::Git);
    h.reply(again, Reply::GitHead(Some(head("C:\\r", "main", None))));
    assert_eq!(
        h.take_effects().count(tab, Slot::GitWatch),
        1,
        "and starts its own"
    );

    h.open("C:\\Temp", vec![]);
    let fx = h.take_effects();
    assert!(fx.cancels(tab, Slot::GitWatch));
    let key = fx.io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(None));
    assert_eq!(h.take_effects().count(tab, Slot::GitWatch), 0);
}

fn read_once(h: &mut Harness, tab: flexdir_core::state::TabId) -> flexdir_core::effect::CancelKey {
    let key = h.take_effects().io(tab, Slot::Git);
    h.reply(key, Reply::GitHead(Some(head("C:\\r", "main", None))));
    key
}

/// §6.1: a change in `.git` reads again; changes while a read runs make one more read after
/// it, not one each.
#[test]
fn s08_6_1_changes_in_git_read_again_and_gather_while_a_read_runs() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![file("a", 1)]);
    let key = read_once(&mut h, tab);
    let watch = h.take_effects().io(tab, Slot::GitWatch);
    h.reply(key, Reply::GitChanges(Some(changes(0, 1, 0, 1))));
    assert_eq!(h.take_effects().count(tab, Slot::Git), 0);

    h.reply(watch, Reply::GitTouched);
    let fx = h.take_effects();
    assert_eq!(fx.count(tab, Slot::Git), 1);
    assert!(matches!(fx.job(tab, Slot::Git), Job::Git(at) if *at == loc("C:\\r")));
    let running = fx.io(tab, Slot::Git);
    h.reply(watch, Reply::GitTouched);
    h.reply(watch, Reply::GitTouched);
    assert_eq!(
        h.take_effects().count(tab, Slot::Git),
        0,
        "one read at a time"
    );
    h.reply(running, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(running, Reply::GitChanges(Some(changes(0, 2, 0, 2))));
    assert_eq!(full(&chip(&h).expect("a chip")), "main \u{00B7} 변경 2");
    let fx = h.take_effects();
    assert_eq!(fx.count(tab, Slot::Git), 1, "the gathered changes, once");
    let last = fx.io(tab, Slot::Git);
    h.reply(last, Reply::GitHead(Some(head("C:\\r", "main", None))));
    h.reply(last, Reply::GitChanges(Some(changes(0, 3, 0, 3))));
    assert_eq!(h.take_effects().count(tab, Slot::Git), 0);
    assert_eq!(full(&chip(&h).expect("a chip")), "main \u{00B7} 변경 3");
}

/// §6.3: after a read gave up, only `F5` reads again.
#[test]
fn s08_6_3_after_giving_up_changes_do_not_read_again() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![file("a", 1)]);
    let key = read_once(&mut h, tab);
    let watch = h.take_effects().io(tab, Slot::GitWatch);
    h.reply(key, Reply::GitChanges(None));
    h.reply(watch, Reply::GitTouched);
    assert_eq!(h.take_effects().count(tab, Slot::Git), 0);

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1)]);
    assert_eq!(h.take_effects().count(tab, Slot::Git), 1);
}

/// §6.1: a change the folder watch applied reads the repository again.
#[test]
fn s08_6_1_a_change_in_the_folder_reads_again() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\r", vec![file("a", 1)]);
    let key = read_once(&mut h, tab);
    h.reply(key, Reply::GitChanges(Some(changes(0, 0, 0, 0))));
    h.take_effects();
    h.change(
        vec![FolderChange::Removed(flexdir_core::text::WStr::from_units(
            &"a".encode_utf16().collect::<Vec<_>>(),
        ))],
        vec![],
    );
    assert_eq!(h.take_effects().count(tab, Slot::Git), 1);
}

/// §6.1: a tab off the screen stops its read and its watch; coming back reads again.
#[test]
fn s08_6_1_a_tab_off_the_screen_neither_reads_nor_watches() {
    let mut h = Harness::new();
    let first = h.active_tab();
    h.open("C:\\r", vec![file("a", 1)]);
    read_once(&mut h, first);
    h.take_effects();
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    let fx = h.take_effects();
    assert!(fx.cancels(first, Slot::Git), "the running read stops");
    assert!(fx.cancels(first, Slot::GitWatch), "the watch stops");
}
