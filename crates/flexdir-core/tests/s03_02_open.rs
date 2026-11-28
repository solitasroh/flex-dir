//! Spec 03 §2: opening a folder. Ways to open, history, the order of one open, progressive
//! fill, completion, failure and the NotFound climb, address rejection, racing opens.
use flexdir_core::command::Command;
use flexdir_core::effect::{Failure, Job, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Target};
use flexdir_core::testing::{dir, file, loc, Harness};

fn submit(h: &mut Harness, path: &str) {
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: path.into(),
    });
}

fn address(h: &Harness) -> String {
    h.view().panes[0].address.text.clone()
}

fn denied(path: &str) -> Reply {
    failed(ErrorKind::AccessDenied, path)
}

fn failed(kind: ErrorKind, path: &str) -> Reply {
    Reply::End(Err(Failure::Location {
        kind,
        at: loc(path),
        code: 0,
    }))
}

fn asks_view_of(h: &mut Harness, path: &str) -> bool {
    let tab = h.active_tab();
    let fx = h.take_effects();
    fx.count(tab, Slot::ViewState) == 1
        && matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc(path))
}

/// §2.3 steps 1-6 in order, and §2.4 "항목 N개 읽는 중…" after each batch.
#[test]
fn s03_2_3_one_open_runs_in_order() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.take_effects();
    h.input(Input::AddressEdit {
        tab,
        text: "C:\\work".into(),
    });
    assert!(h.take_effects().is_empty(), "typing opens nothing");

    submit(&mut h, "C:\\work");
    let fx = h.take_effects();
    for slot in [Slot::Enumerate, Slot::Watch, Slot::ViewState] {
        assert!(
            fx.cancels(tab, slot),
            "{slot:?} of the previous open is cancelled at once"
        );
    }
    assert!(matches!(fx.job(tab, Slot::Watch), Job::Watch(l) if *l == loc("C:\\work")));
    assert_eq!(
        fx.count(tab, Slot::Enumerate),
        0,
        "enumeration waits for the view state"
    );
    let view = fx.io(tab, Slot::ViewState);

    h.reply(view, Reply::FolderView(None));
    let fx = h.take_effects();
    let en = fx.io(tab, Slot::Enumerate);
    assert!(
        matches!(fx.job(tab, Slot::Enumerate), Job::Enumerate { folder, .. } if *folder == loc("C:\\work"))
    );
    assert_eq!(h.status(), "항목 0개 읽는 중…");
    assert_eq!(address(&h), "C:\\work");

    h.reply(en, Reply::Batch(vec![file("a", 1)]));
    assert_eq!(h.status(), "항목 1개 읽는 중…");
    h.reply(
        en,
        Reply::Batch((0..256).map(|i| file(&format!("b{i:03}"), 1)).collect()),
    );
    assert_eq!(h.status(), "항목 257개 읽는 중…");
    h.reply(en, Reply::End(Ok(())));

    let fx = h.take_effects();
    assert_eq!(
        fx.count(tab, Slot::FreeSpace),
        0,
        "free space waits for the list"
    );
    h.run_compute(fx.io(tab, Slot::Compute));
    assert_eq!(h.status(), "항목 257개");
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::FreeSpace), Job::FreeSpace(l) if *l == loc("C:\\work")));
}

/// §2.4, spec 01 §10.4: 300 items arrive as [1, 256, 43]; each batch shows at once, in
/// arrival order, and the list is fully sorted once at the end.
#[test]
fn s03_2_4_fills_progressively_1_256_43() {
    let mut h = Harness::new();
    submit(&mut h, "C:\\big");
    let en = h.answer_view(None);
    let name = |i: usize| format!("f{i:03}");
    let batches: [Vec<usize>; 3] = [vec![299], (0..256).collect(), (256..299).collect()];
    let mut shown = 0;
    for batch in &batches {
        h.reply(
            en,
            Reply::Batch(batch.iter().map(|&i| file(&name(i), 1)).collect()),
        );
        shown += batch.len();
        assert_eq!(h.names().len(), shown);
        assert_eq!(h.status(), format!("항목 {shown}개 읽는 중…"));
    }
    assert_eq!(shown, 300);
    assert_eq!(h.names()[0], "f299", "batches are appended as received");

    h.reply(en, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.names(), (0..300).map(name).collect::<Vec<_>>());
    assert_eq!(h.status(), "항목 300개");
}

/// §2.3-4: the previous folder's items stay, unselected, until the first batch replaces them.
#[test]
fn s03_2_3_previous_list_stays_until_the_first_batch() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("a1", 1), file("a2", 1)]);
    h.select(&["a1"]);
    submit(&mut h, "C:\\b");
    let en = h.answer_view(None);
    assert_eq!(h.names(), ["a1", "a2"]);
    assert!(h.selected().is_empty());
    h.reply(en, Reply::Batch(vec![file("b1", 1)]));
    assert_eq!(h.names(), ["b1"]);
}

/// §2.5: an empty folder ends `Empty`; a single batch needs no sort.
#[test]
fn s03_2_5_completion_sets_empty_or_idle() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![file("a1", 1)]);
    assert_eq!(h.take_effects().count(tab, Slot::Compute), 0);
    assert_eq!(h.status(), "항목 1개");
    assert_eq!(h.view().panes[0].empty_text, None);

    h.open("C:\\empty", vec![]);
    assert!(h.names().is_empty());
    assert_eq!(h.status(), "빈 폴더");
    assert_eq!(
        h.view().panes[0].empty_text,
        Some("이 폴더는 비어 있습니다.")
    );
}

/// §2.8: 300 slow items, then a 2-item folder. The slow folder's batches, end and failure
/// are dropped; so is a view state that answers after a newer open started.
#[test]
fn s03_2_8_a_later_open_drops_the_earlier_ones_results() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    // The slow open comes from `상위로`: an address is not taken while its own open runs.
    h.open("C:\\slow\\sub", vec![]);
    h.command(Command::GoUp, Target::Active);
    let slow = h.answer_view(None);
    h.reply(slow, Reply::Batch(vec![file("s000", 1)]));
    h.take_effects();

    submit(&mut h, "C:\\fast");
    assert!(h.take_effects().cancels(tab, Slot::Enumerate));
    h.reply(
        slow,
        Reply::Batch((1..257).map(|i| file(&format!("s{i:03}"), 1)).collect()),
    );
    h.serve(vec![file("a", 1), file("b", 1)]);
    h.reply(slow, Reply::Batch(vec![file("s299", 1)]));
    h.reply(slow, denied("C:\\slow"));

    assert_eq!(h.names(), ["a", "b"]);
    assert_eq!(h.status(), "항목 2개");
    assert_eq!(address(&h), "C:\\fast");
    assert!(!h.view().status.error);

    submit(&mut h, "C:\\x");
    let x_view = h.take_effects().io(tab, Slot::ViewState);
    h.command(Command::Refresh, Target::Active);
    h.take_effects();
    h.reply(x_view, Reply::FolderView(None));
    assert!(
        h.take_effects().is_empty(),
        "a stale view state starts nothing"
    );
    assert_eq!(
        address(&h),
        "C:\\fast",
        "the folder changes when the view state is applied"
    );
}

/// §2.4 merge path, §2.5, §5: rereading the same folder keeps selection and focus, drops only
/// vanished names, and shows nothing of the reread until it ends.
#[test]
fn s03_2_5_rereading_the_same_folder_keeps_selection_and_focus() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open(
        "C:\\a",
        vec![file("a", 1024), file("b", 1024), file("c", 1)],
    );
    h.select(&["a", "b"]);
    h.focus("b");
    h.take_effects();

    h.command(Command::Refresh, Target::Active);
    let en = h.answer_view(None);
    assert_eq!(h.selected(), ["a", "b"]);
    h.reply(en, Reply::Batch(vec![file("a", 1024)]));
    h.reply(
        en,
        Reply::Batch(vec![file("b", 1024), file("c", 1), file("d", 1)]),
    );
    assert_eq!(
        h.names(),
        ["a", "b", "c"],
        "batches are held back until the end"
    );
    assert_eq!(h.status(), "항목 4개 읽는 중…");
    h.reply(en, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.names(), ["a", "b", "c", "d"]);
    assert_eq!(h.selected(), ["a", "b"]);
    assert_eq!(h.focused().as_deref(), Some("b"));
    assert_eq!(h.status(), "4개 중 2개 선택 · 2 KB");

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1024), file("c", 1)]);
    assert_eq!(h.names(), ["a", "c"]);
    assert_eq!(h.selected(), ["a"]);
    assert_eq!(
        h.focused(),
        None,
        "the focus name stays but no row carries it"
    );
    assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB");

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![]);
    assert!(h.names().is_empty());
    assert_eq!(h.status(), "빈 폴더");
    assert!(h.take_effects().count(tab, Slot::FreeSpace) > 0);
}

/// §2.3-4, uncertain 19: every open, a same-folder reread included, puts the folder's path
/// back into the address box.
#[test]
fn s03_2_3_an_open_overwrites_the_address_box() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![]);
    h.input(Input::AddressEdit {
        tab,
        text: "C:\\a\\typ".into(),
    });
    assert_eq!(address(&h), "C:\\a\\typ");
    h.command(Command::Refresh, Target::Active);
    h.answer_view(None);
    assert_eq!(address(&h), "C:\\a");
}

/// §2.1 table and §2.2: which ways record history, and what back, forward, up do.
#[test]
fn s03_2_1_ways_to_open_and_history() {
    let mut h = Harness::new();
    h.take_effects();
    for cmd in [
        Command::Refresh,
        Command::GoBack,
        Command::GoForward,
        Command::GoUp,
    ] {
        h.command(cmd, Target::Active);
        assert!(
            h.take_effects().is_empty(),
            "{cmd:?} with no folder does nothing"
        );
    }

    h.open("C:\\a\\b", vec![]);
    h.take_effects();
    h.command(Command::GoBack, Target::Active);
    assert!(h.take_effects().is_empty(), "nothing to go back to");

    h.command(Command::GoUp, Target::Active);
    assert!(asks_view_of(&mut h, "C:\\a"));
    h.serve(vec![]);
    h.command(Command::GoBack, Target::Active);
    assert!(
        asks_view_of(&mut h, "C:\\a\\b"),
        "up is recorded, back returns to the child"
    );
    h.serve(vec![]);
    h.command(Command::GoForward, Target::Active);
    assert!(asks_view_of(&mut h, "C:\\a"));
    h.serve(vec![]);
    h.take_effects();
    h.command(Command::GoForward, Target::Active);
    assert!(h.take_effects().is_empty(), "nothing to go forward to");

    h.command(Command::Refresh, Target::Active);
    assert!(asks_view_of(&mut h, "C:\\a"));
    h.serve(vec![]);
    h.command(Command::GoBack, Target::Active);
    assert!(asks_view_of(&mut h, "C:\\a\\b"), "refresh records nothing");
    h.serve(vec![]);

    h.open("C:\\", vec![]);
    h.take_effects();
    h.command(Command::GoUp, Target::Active);
    assert!(h.take_effects().is_empty(), "a drive root has no parent");
    h.open("c:\\", vec![]);
    h.take_effects();
    h.command(Command::GoBack, Target::Active);
    assert!(
        asks_view_of(&mut h, "C:\\a\\b"),
        "the same place in another case is not recorded"
    );
}

/// §2.6: a failed open keeps the path, empties the list, shows the reason, asks neither free
/// space nor anything else, and lets go of the watch.
#[test]
fn s03_2_6_a_failed_open_empties_the_list_and_keeps_the_path() {
    #[rustfmt::skip]
    let cases: [(Reply, &str); 3] = [
        (denied("C:\\b"),                              "액세스가 거부되었습니다 — C:\\b"),
        (failed(ErrorKind::DeviceNotReady, "C:\\b"),   "드라이브가 준비되지 않았습니다 — C:\\b"),
        // An out-of-contract failure reads as the unclassified one, never its own text.
        (Reply::End(Err(Failure::Other("boom".into()))), "열 수 없습니다 — C:\\b"),
    ];
    for (failure, reason) in cases {
        let mut h = Harness::new();
        let tab = h.active_tab();
        h.open("C:\\a", vec![file("a1", 1)]);
        submit(&mut h, "C:\\b");
        let en = h.answer_view(None);
        h.reply(en, Reply::Batch(vec![file("partial", 1)]));
        h.take_effects();
        h.reply(en, failure);

        assert!(h.names().is_empty(), "{reason}");
        assert_eq!(h.status(), reason);
        assert!(h.view().status.error, "{reason}");
        assert_eq!(address(&h), "C:\\b", "{reason}");
        assert_eq!(h.view().panes[0].empty_text, None, "{reason}");
        let fx = h.take_effects();
        assert_eq!(fx.count(tab, Slot::FreeSpace), 0, "{reason}");
        assert_eq!(
            fx.count(tab, Slot::ViewState),
            0,
            "{reason}: only NotFound climbs"
        );
        assert!(fx.cancels(tab, Slot::Watch), "{reason}");
    }
}

/// §2.6: NotFound climbs one level, records the parent like any move, and shows the vanished
/// folder's reason over the parent's list.
#[test]
fn s03_2_6_not_found_climbs_one_level() {
    let mut h = Harness::new();
    h.open("C:\\Temp", vec![dir("Gone")]);
    submit(&mut h, "C:\\Temp\\Gone");
    let en = h.answer_view(None);
    h.take_effects();
    h.reply(en, failed(ErrorKind::NotFound, "C:\\Temp\\Gone"));
    assert!(asks_view_of(&mut h, "C:\\Temp"));
    assert_eq!(h.status(), "경로를 찾을 수 없습니다 — C:\\Temp\\Gone");
    assert!(
        h.view().status.error,
        "the failure shows until the parent is listed"
    );

    h.serve(vec![file("a", 1)]);
    assert_eq!(h.names(), ["a"]);
    assert_eq!(h.status(), "경로를 찾을 수 없습니다 — C:\\Temp\\Gone");
    assert!(!h.view().status.error);
    assert_eq!(address(&h), "C:\\Temp");

    // History is [Temp, Gone, Temp]: back retries the vanished folder and climbs again.
    h.take_effects();
    h.command(Command::GoBack, Target::Active);
    assert!(asks_view_of(&mut h, "C:\\Temp\\Gone"));
    let en = h.answer_view(None);
    h.reply(en, failed(ErrorKind::NotFound, "C:\\Temp\\Gone"));
    h.serve(vec![file("a", 1)]);
    h.take_effects();
    h.command(Command::GoForward, Target::Active);
    assert!(
        h.take_effects().is_empty(),
        "the climb cut the forward entries"
    );

    h.select(&["a"]);
    assert_eq!(
        h.status(),
        "1개 중 1개 선택 · 1 KB",
        "the next rebuild overwrites the reason"
    );
}

/// §2.6: no chain of climbs, no climb from a root, no climb for other kinds.
#[test]
fn s03_2_6_the_climb_stops_after_one_level() {
    let mut h = Harness::new();
    submit(&mut h, "C:\\a\\b\\c");
    let en = h.answer_view(None);
    h.reply(en, failed(ErrorKind::NotFound, "C:\\a\\b\\c"));
    let en = h.answer_view(None);
    h.take_effects();
    h.reply(en, failed(ErrorKind::NotFound, "C:\\a\\b"));
    assert!(h.take_effects().count(h.active_tab(), Slot::ViewState) == 0);
    assert_eq!(h.status(), "경로를 찾을 수 없습니다 — C:\\a\\b");
    assert!(h.view().status.error);
    assert_eq!(address(&h), "C:\\a\\b");

    let mut h = Harness::new();
    submit(&mut h, "Z:\\");
    let en = h.answer_view(None);
    h.take_effects();
    h.reply(en, failed(ErrorKind::NotFound, "Z:\\"));
    assert!(h.take_effects().count(h.active_tab(), Slot::ViewState) == 0);
    assert!(h.view().status.error);
}

/// §2.7 with the wording of §20.2: a rejected address enumerates nothing, touches neither
/// folder nor list, and leaves what was typed.
#[test]
fn s03_2_7_a_rejected_address_opens_nothing() {
    #[rustfmt::skip]
    const CASES: &[(&str, &str)] = &[
        ("",              "경로를 입력하세요"),
        ("   ",           "경로를 입력하세요"),
        ("docs",          "전체 경로를 입력하세요 — docs"),
        ("C:\\Temp\\a<b", "경로에 쓸 수 없는 문자가 있습니다 — C:\\Temp\\a<b"),
        ("C:\\Temp\\a:b", "경로에 ':' 를 쓸 수 없습니다 — C:\\Temp\\a:b"),
        ("\\\\",          "서버 이름이 없습니다 — \\\\서버\\공유 형태로 입력하세요 — \\\\"),
    ];
    for &(input, reason) in CASES {
        let mut h = Harness::new();
        let tab = h.active_tab();
        h.open("C:\\Temp", vec![file("a", 1)]);
        h.take_effects();
        h.input(Input::AddressEdit {
            tab,
            text: input.into(),
        });
        submit(&mut h, input);
        assert!(h.take_effects().is_empty(), "{input:?}");
        assert_eq!(h.status(), reason, "{input:?}");
        assert!(h.view().status.error, "{input:?}");
        assert_eq!(h.names(), ["a"], "{input:?}");
        assert_eq!(address(&h), input, "the typo stays to be fixed");

        // Uncertain 3: the reason outlives a selection change, until the next open.
        h.select(&["a"]);
        assert_eq!(h.status(), reason, "{input:?}");
        h.command(Command::Refresh, Target::Active);
        h.serve(vec![file("a", 1)]);
        assert_eq!(h.status(), "1개 중 1개 선택 · 1 KB", "{input:?}");
    }

    let mut h = Harness::new();
    submit(&mut h, "C:/Temp/");
    assert!(asks_view_of(&mut h, "C:\\Temp"));
}
