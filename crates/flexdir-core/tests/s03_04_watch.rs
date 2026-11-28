//! Spec 03 §4: external changes. Applying a change group, holding it during an open, overflow
//! and its backoff, a dead watch, pause and resume.
use std::time::Duration;

use flexdir_core::command::Command;
use flexdir_core::effect::{Failure, Job, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::item::FolderChange::{self, Added, Changed, Overflow, Removed};
use flexdir_core::msg::{Input, Target};
use flexdir_core::persist::{GlobalViewState, PaneRecord, TabRecord, DEFAULT_COLUMNS};
use flexdir_core::settings::Settings;
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{file, loc, Effects, Harness};
use flexdir_core::text::WStr;

fn renamed(old: &str, new: &str) -> FolderChange {
    FolderChange::Renamed {
        old: WStr::from(old),
        new: WStr::from(new),
    }
}

fn added(name: &str) -> FolderChange {
    Added(WStr::from(name))
}

fn removed(name: &str) -> FolderChange {
    Removed(WStr::from(name))
}

fn opened(names: &[&str]) -> Harness {
    let mut h = Harness::new();
    h.open("C:\\w", names.iter().map(|n| file(n, 1024)).collect());
    h.take_effects();
    h
}

type Names = &'static [&'static str];

/// §4.3 "테스트가 고정한 예": (list, selection, notifications, names found when read back,
/// resulting list, resulting selection).
#[test]
fn s03_4_3_a_change_group_is_merged_in_place() {
    let cases: [(Names, Names, Vec<FolderChange>, Names, Names, Names); 6] = [
        (
            &["a", "c"],
            &[],
            vec![added("b")],
            &["b"],
            &["a", "b", "c"],
            &[],
        ),
        (
            &["a", "b"],
            &["a", "b"],
            vec![removed("b")],
            &[],
            &["a"],
            &["a"],
        ),
        (
            &["a", "b"],
            &["a"],
            vec![renamed("a", "z")],
            &["z"],
            &["b", "z"],
            &["z"],
        ),
        (
            &["a", "b", "c"],
            &["b"],
            vec![renamed("b", "b2"), removed("c"), added("d")],
            &["b2", "d"],
            &["a", "b2", "d"],
            &["b2"],
        ),
        (
            &["a", "c"],
            &["c"],
            vec![added("b"), removed("a"), renamed("c", "d")],
            &["b", "d"],
            &["b", "d"],
            &["d"],
        ),
        // The notification is not trusted: a name that reads back as gone leaves the list.
        (
            &["a", "b"],
            &["b"],
            vec![added("x"), Changed(WStr::from("b"))],
            &[],
            &["a"],
            &[],
        ),
    ];
    for (start, selection, changes, found, list, selected) in cases {
        let mut h = opened(start);
        if !selection.is_empty() {
            h.select(selection);
        }
        let what = format!("{start:?} {changes:?}");
        h.change(changes, found.iter().map(|n| file(n, 1024)).collect());
        assert_eq!(h.names(), list, "{what}");
        assert_eq!(h.selected(), selected, "{what}");
        assert!(!h.view().status.error, "{what}");
    }
}

/// §4.3 row 4: a changed entry is read back and its row rebuilt; the selection is untouched.
#[test]
fn s03_4_3_a_changed_entry_gets_a_new_row() {
    let mut h = opened(&["a", "b"]);
    h.select(&["a"]);
    h.change(vec![Changed(WStr::from("b"))], vec![file("b", 4096)]);
    assert_eq!(h.names(), ["a", "b"]);
    assert_eq!(h.selected(), ["a"]);
    let view = h.view();
    let sizes: Vec<&str> = view.panes[0]
        .area
        .cells
        .iter()
        .map(|c| c.size.as_str())
        .collect();
    assert_eq!(sizes, ["1 KB", "4 KB"]);
    assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB");
}

/// §4.3 row 7: removing the last entry makes the folder empty.
#[test]
fn s03_4_3_the_last_removal_leaves_an_empty_folder() {
    let mut h = opened(&["a"]);
    h.change(vec![removed("a")], vec![]);
    assert!(h.names().is_empty());
    assert_eq!(h.status(), "빈 폴더");
    assert_eq!(
        h.view().panes[0].empty_text,
        Some("이 폴더는 비어 있습니다.")
    );

    h.change(vec![added("n")], vec![file("n", 1)]);
    assert_eq!(h.names(), ["n"]);
    assert_eq!(h.view().panes[0].empty_text, None);
}

/// §4.2: 100 notifications arriving as groups of 64 and 36 are all reflected.
#[test]
fn s03_4_2_a_hundred_notifications_all_land() {
    let mut h = opened(&[]);
    let names: Vec<String> = (0..100).map(|i| format!("n{i:03}")).collect();
    for group in names.chunks(64) {
        h.change(
            group.iter().map(|n| added(n)).collect(),
            group.iter().map(|n| file(n, 1)).collect(),
        );
    }
    assert_eq!(h.names(), names);
    assert_eq!(h.status(), "항목 100개");
}

/// §4.3-1: changes that arrive while the folder is being listed wait for the end.
#[test]
fn s03_4_3_changes_wait_for_the_listing_to_end() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\w".into(),
    });
    let watch = h.take_effects().io(tab, Slot::Watch);
    h.reply(watch, Reply::Changes(vec![added("early")]));
    let en = h.answer_view(None);
    h.reply(watch, Reply::Changes(vec![added("late")]));
    h.reply(en, Reply::Batch(vec![file("a", 1)]));
    assert_eq!(h.take_effects().count(tab, Slot::Stat), 0);

    h.reply(en, Reply::End(Ok(())));
    let fx = h.take_effects();
    let Job::Stat { names, folder, .. } = fx.job(tab, Slot::Stat) else {
        panic!("held changes are read back once the listing ended")
    };
    assert_eq!(*folder, loc("C:\\w"));
    assert_eq!(names, &[WStr::from("early"), WStr::from("late")]);
    h.answer_stat(fx.io(tab, Slot::Stat), &[file("late", 1)]);
    h.settle();
    assert_eq!(h.names(), ["a", "late"]);
}

/// §4.2: groups are applied one after another; one that arrives while the previous is being
/// read back waits its turn.
#[test]
fn s03_4_2_groups_apply_in_order() {
    let mut h = opened(&["a"]);
    let tab = h.active_tab();
    let watch = h.watch_key();
    h.reply(watch, Reply::Changes(vec![added("x")]));
    let first = h.take_effects().io(tab, Slot::Stat);
    h.reply(watch, Reply::Changes(vec![removed("x"), added("y")]));
    assert!(h.take_effects().is_empty());

    h.answer_stat(first, &[file("x", 1)]);
    h.settle();
    assert_eq!(h.names(), ["a", "x"]);
    let second = h.take_effects().io(tab, Slot::Stat);
    h.answer_stat(second, &[file("y", 1)]);
    h.settle();
    assert_eq!(h.names(), ["a", "y"]);
}

/// Design §4.2: a merge cut from a list that has moved since is dropped and cut again, so
/// a sort the user asked for meanwhile is not undone and no change is lost.
#[test]
fn s03_4_3_a_result_for_a_moved_list_is_recomputed() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open(
        "C:\\w",
        vec![file("a", 300), file("b", 100), file("c", 200)],
    );
    h.take_effects();

    h.command(Command::SortBy(SortKey::Size), Target::Active);
    let fx = h.take_effects();
    let Job::Compute(sort) = fx.job(tab, Slot::Compute) else {
        panic!("a sort change asks for a sort")
    };
    let (key, stale) = (fx.io(tab, Slot::Compute), sort.clone().run());

    h.change(vec![added("d")], vec![file("d", 50)]);
    assert_eq!(h.names(), ["d", "b", "c", "a"]);
    h.take_effects();
    h.reply(key, stale);
    assert_eq!(
        h.names(),
        ["d", "b", "c", "a"],
        "the older list does not come back"
    );
    h.settle();
    assert_eq!(h.names(), ["d", "b", "c", "a"]);
}

/// §4.3-2: a folder that failed to open applies nothing and lets go of its watch.
#[test]
fn s03_4_3_a_failed_folder_takes_no_changes() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\w".into(),
    });
    let watch = h.take_effects().io(tab, Slot::Watch);
    let en = h.answer_view(None);
    h.reply(watch, Reply::Changes(vec![added("held")]));
    h.take_effects();
    h.reply(
        en,
        Reply::End(Err(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("C:\\w"),
            code: 5,
        })),
    );
    assert!(h.take_effects().cancels(tab, Slot::Watch));
    h.reply(watch, Reply::Changes(vec![added("after")]));
    assert!(h.take_effects().is_empty());
    assert!(h.names().is_empty());
    assert_eq!(h.status(), "액세스가 거부되었습니다 — C:\\w");
}

/// §2.8, §4.1: results of a watch that belongs to an older open never reach the new list.
#[test]
fn s03_4_1_a_stale_watch_reaches_nothing() {
    let mut h = opened(&["a"]);
    let tab = h.active_tab();
    let old_watch = h.watch_key();
    h.reply(old_watch, Reply::Changes(vec![added("x")]));
    let stat = h.take_effects().io(tab, Slot::Stat);

    h.open("C:\\other", vec![file("o", 1)]);
    let fx = h.take_effects();
    assert!(fx.cancels(tab, Slot::Watch) && fx.cancels(tab, Slot::Stat));
    h.answer_stat(stat, &[file("x", 1)]);
    h.reply(old_watch, Reply::Changes(vec![added("y")]));
    assert!(h.take_effects().is_empty());
    assert_eq!(h.names(), ["o"]);
}

/// §4.3-5, uncertain 12: a failed read-back ends the watch quietly; the list stays valid.
#[test]
fn s03_4_3_a_failed_read_back_ends_the_watch() {
    let mut h = opened(&["a"]);
    let tab = h.active_tab();
    let watch = h.watch_key();
    h.reply(watch, Reply::Changes(vec![added("x")]));
    let stat = h.take_effects().io(tab, Slot::Stat);
    h.reply(stat, Reply::End(Err(Failure::Other("io".into()))));
    assert!(h.take_effects().cancels(tab, Slot::Watch));
    assert_eq!(h.names(), ["a"]);
    assert_eq!(h.status(), "항목 1개");
    h.reply(watch, Reply::Changes(vec![added("y")]));
    assert!(h.take_effects().is_empty());
}

/// One overflow for the active tab's current watch, and what the core asked for in answer.
fn overflow(h: &mut Harness) -> Effects {
    let watch = h.watch_key();
    h.take_effects();
    h.reply(watch, Reply::Changes(vec![Overflow]));
    h.take_effects()
}

fn wait_of(fx: &Effects) -> Option<Duration> {
    fx.timer().map(|(_, after)| after)
}

/// §4.4 and spec 01 §11.3: the wait before the n-th consecutive overflow's reread, and the
/// "auto refresh slowed" tail from the third on.
#[test]
fn s03_4_4_consecutive_overflows_wait_longer() {
    #[rustfmt::skip]
    const WAITS_MS: &[u64] = &[0, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000];
    const TAIL: &str = " · 자동 갱신이 느려졌습니다 — 새로 고침(F5)";
    let mut h = opened(&["a"]);
    let tab = h.active_tab();
    for (n, &wait) in WAITS_MS.iter().enumerate() {
        let fx = overflow(&mut h);
        assert_eq!(h.status().ends_with(TAIL), n >= 2, "overflow {n}");
        match fx.timer() {
            None => {
                assert_eq!(wait, 0, "overflow {n} rereads at once");
                assert_eq!(fx.count(tab, Slot::ViewState), 1, "overflow {n}");
            }
            Some((id, after)) => {
                assert_eq!(after, Duration::from_millis(wait), "overflow {n}");
                assert_eq!(fx.count(tab, Slot::ViewState), 0, "overflow {n} waits");
                // More overflows during the wait neither count nor start a second wait.
                assert!(overflow(&mut h).is_empty(), "overflow {n}");
                h.fire(id);
                let reread = h.take_effects().count(tab, Slot::ViewState);
                assert_eq!(reread, 1, "overflow {n} rereads after the wait");
            }
        }
        h.serve(vec![file("a", 1024)]);
        assert_eq!(h.status().ends_with(TAIL), n >= 2, "overflow {n}");
        h.advance_ms(120);
    }
    assert_eq!(h.status(), format!("항목 1개{TAIL}"));

    // Uncertain 1: F5 does not clear it; leaving the folder does.
    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1024)]);
    assert!(h.status().ends_with(TAIL));
    h.open("C:\\elsewhere", vec![file("e", 1)]);
    assert_eq!(h.status(), "항목 1개");
    assert_eq!(
        wait_of(&overflow(&mut h)),
        None,
        "the count starts over in a new folder"
    );
}

/// §4.4-1: overflows up to 3 seconds apart (inclusive) are one storm; a longer gap resets.
#[test]
fn s03_4_4_three_seconds_apart_is_still_consecutive() {
    #[rustfmt::skip]
    const CASES: &[(u64, Option<u64>)] = &[
        (0,     Some(500)),
        (3_000, Some(500)),
        (3_001, None),
    ];
    for &(gap_ms, wait) in CASES {
        let mut h = opened(&["a"]);
        assert_eq!(wait_of(&overflow(&mut h)), None);
        h.serve(vec![file("a", 1)]);
        h.advance_ms(gap_ms);
        let asked = wait_of(&overflow(&mut h));
        assert_eq!(asked, wait.map(Duration::from_millis), "gap {gap_ms} ms");
    }
}

/// §4.4-3: moving away or pausing during the wait cancels the reread.
#[test]
fn s03_4_4_leaving_during_the_wait_cancels_the_reread() {
    for leave in [
        (|h: &mut Harness| h.open("C:\\other", vec![file("o", 1)])) as fn(&mut Harness),
        |h: &mut Harness| {
            h.pause();
        },
    ] {
        let mut h = opened(&["a"]);
        assert_eq!(wait_of(&overflow(&mut h)), None);
        h.serve(vec![file("a", 1)]);
        let (id, _) = overflow(&mut h).timer().expect("the second overflow waits");
        leave(&mut h);
        h.take_effects();
        h.fire(id);
        assert!(h.take_effects().is_empty());
    }
}

/// §4.4 example: a, b selected; b deleted and z created behind an overflow. The reread keeps
/// the surviving selection by name.
#[test]
fn s03_4_4_an_overflow_reread_keeps_the_selection_by_name() {
    let mut h = opened(&["a", "b"]);
    h.select(&["a", "b"]);
    assert_eq!(wait_of(&overflow(&mut h)), None);
    h.serve(vec![file("a", 1024), file("z", 1024)]);
    assert_eq!(h.names(), ["a", "z"]);
    assert_eq!(h.selected(), ["a"]);
    assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB");
}

/// §4.5, §4.2: a watch that ends or dies leaves the list and the status alone.
#[test]
fn s03_4_5_a_dead_watch_leaves_the_list_valid() {
    for end in [Ok(()), Err(Failure::Other("watch died".into()))] {
        let mut h = opened(&["a"]);
        let watch = h.watch_key();
        h.reply(watch, Reply::End(end));
        assert!(h.take_effects().is_empty());
        assert_eq!(h.names(), ["a"]);
        assert_eq!(h.status(), "항목 1개");
        assert!(!h.view().status.error);
    }
}

/// §4.6: pausing lets go of the watch only; resuming waits for the watch to have really ended,
/// then rereads once.
#[test]
fn s03_4_6_pause_lets_go_of_the_watch_and_resume_rereads() {
    let mut h = opened(&["a", "b"]);
    let tab = h.active_tab();
    h.select(&["a"]);
    h.focus("a");
    let watch = h.watch_key();

    let released = h.pause().expect("an open tab holds a watch");
    assert_eq!(released, watch);
    let fx = h.take_effects();
    assert!(fx.cancels(tab, Slot::Watch));
    assert!(!fx.cancels(tab, Slot::Enumerate));
    assert_eq!(
        fx.jobs().len(),
        1,
        "the tab in front only looks for its tools"
    );

    h.reply(watch, Reply::Changes(vec![added("x")]));
    assert!(h.take_effects().is_empty(), "a paused tab takes no changes");

    h.resume();
    assert!(
        h.take_effects().jobs().is_empty(),
        "the reread waits for the watch to end"
    );
    assert_eq!(h.names(), ["a", "b"]);
    assert_eq!(h.selected(), ["a"]);
    assert_eq!(h.focused().as_deref(), Some("a"));
    h.reply(released, Reply::Released);
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::Watch), Job::Watch(l) if *l == loc("C:\\w")));
    assert_eq!(fx.count(tab, Slot::ViewState), 1);
    h.serve(vec![file("a", 1024), file("b", 1024), file("x", 1024)]);
    assert_eq!(h.names(), ["a", "b", "x"]);
    assert_eq!(h.selected(), ["a"]);

    h.take_effects();
    h.command(Command::GoBack, Target::Active);
    assert!(
        h.take_effects().is_empty(),
        "the reread recorded no history"
    );
}

/// §4.6: a tab that never opened pauses without effect, and a restored background tab's
/// folder is opened, with history, the first time the tab comes on screen.
#[test]
fn s03_4_6_a_pending_tab_opens_on_first_activation() {
    let mut h = Harness::new();
    h.take_effects();
    assert_eq!(h.pause(), None);

    let tabs = vec![
        TabRecord {
            folder: loc("C:\\shown"),
            pinned: false,
            title: None,
        },
        TabRecord {
            folder: loc("C:\\later"),
            pinned: false,
            title: None,
        },
    ];
    let saved = GlobalViewState {
        panes: Some(vec![PaneRecord {
            tabs,
            active: 0,
            columns: DEFAULT_COLUMNS,
        }]),
        ..GlobalViewState::default()
    };
    let mut h = Harness::restored(Some(saved), Settings::default());
    h.serve(vec![]);
    let tab = h.view().panes[0].tabs[1].id;
    let fx = h.take_effects();
    assert_eq!(
        fx.count(tab, Slot::ViewState),
        0,
        "a pending folder is not listed"
    );

    h.command(Command::ActivateTab, Target::Tab(tab));
    let shown = h.view().panes[0].tabs[0].id;
    let let_go = h.take_effects().released(shown);
    h.reply(let_go.expect("the shown tab's watch"), Reply::Released);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\later"))
    );
    h.serve(vec![file("a", 1)]);
    h.open("C:\\next", vec![]);
    h.take_effects();
    h.command(Command::GoBack, Target::Active);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\later"))
    );
}

/// §4.5, §4.6: a watch that could not start ends on its own, and nothing more comes from
/// it. A tab that came in front just before that end was handled waits for that watch, and
/// opens when the end arrives.
#[test]
fn s03_4_6_a_watch_that_ended_by_itself_lets_the_coming_tab_open() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a", 1)]);
    let watch = h.watch_key();
    h.take_effects();
    h.command(Command::NewTab, Target::Active);
    let coming = h.active_tab();
    assert_eq!(h.take_effects().count(coming, Slot::ViewState), 0);
    h.reply(
        watch,
        Reply::End(Err(Failure::Other("not supported".into()))),
    );
    assert_eq!(h.take_effects().count(coming, Slot::ViewState), 1);
}
