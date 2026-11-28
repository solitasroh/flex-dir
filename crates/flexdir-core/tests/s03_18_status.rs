//! Spec 03 §18: the status bar. Left text, drive free space on the right, and that it shows
//! the active tab's line at all (`design/behavior-decisions.md` A-1).
use flexdir_core::command::Command;
use flexdir_core::effect::{Failure, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Target};
use flexdir_core::testing::{dir, file, loc, Harness};

const GIB: u64 = 1 << 30;

/// §18.1 table: (entries, selected names, left text). Sizes count selected files only.
#[test]
fn s03_18_1_left_text() {
    let many =
        |n: usize| -> Vec<_> { (0..n).map(|i| file(&format!("f{i:04}"), 419_430)).collect() };
    let mut with_dir = many(231);
    with_dir.push(dir("d"));
    #[rustfmt::skip]
    let cases: Vec<(Vec<_>, &[&str], &str)> = vec![
        (vec![],      &[],                               "빈 폴더"),
        (many(1_204), &[],                               "항목 1,204개"),
        (many(232),   &["f0000", "f0001", "f0002"],      "232개 중 3개 선택 · 1.2 MB"),
        // A selected folder counts as selected and adds no bytes.
        (with_dir,    &["d", "f0000", "f0001", "f0002"], "232개 중 4개 선택 · 1.2 MB"),
    ];
    for (entries, selection, text) in cases {
        let mut h = Harness::new();
        h.open("C:\\a", entries);
        if !selection.is_empty() {
            h.select(selection);
        }
        assert_eq!(h.status(), text);
        assert!(!h.view().status.error, "{text}");
    }
}

/// §18.1: while reading, and in the error status, a selection change does not rebuild the
/// text; the summary appears when the reading ends.
#[test]
fn s03_18_1_progress_and_reason_outrank_the_summary() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![file("a", 1024), file("b", 1024)]);
    h.command(Command::Refresh, Target::Active);
    let en = h.answer_view(None);
    h.reply(en, Reply::Batch(vec![file("a", 1024)]));
    h.select(&["a"]);
    assert_eq!(h.status(), "항목 1개 읽는 중…");
    h.reply(en, Reply::Batch(vec![file("b", 1024)]));
    h.reply(en, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB");

    // Uncertain 3: a rejected address is an error status over a live list.
    h.input(Input::AddressSubmit {
        tab,
        text: "docs".into(),
    });
    h.select(&["b"]);
    assert_eq!(h.status(), "전체 경로를 입력하세요 — docs");

    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\locked".into(),
    });
    let en = h.answer_view(None);
    h.reply(
        en,
        Reply::End(Err(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("C:\\locked"),
            code: 5,
        })),
    );
    assert_eq!(h.status(), "액세스가 거부되었습니다 — C:\\locked");
    assert!(h.view().status.error);
}

/// §18.2: free space is asked after every successful open and shown when it answers;
/// unknown is blank, never `0 B`.
#[test]
fn s03_18_2_free_space() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    assert_eq!(h.view().status.right, "");
    h.take_effects();

    h.open("C:\\a", vec![file("a", 1)]);
    let asked = h.take_effects().io(tab, Slot::FreeSpace);
    assert_eq!(
        h.view().status.right,
        "",
        "the open does not wait for the answer"
    );
    h.reply(asked, Reply::FreeSpace(Some((213 * GIB, 500 * GIB))));
    assert_eq!(h.view().status.right, "여유 공간 213.0 GB");

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1)]);
    let again = h.take_effects().io(tab, Slot::FreeSpace);
    h.reply(again, Reply::FreeSpace(None));
    assert_eq!(h.view().status.right, "");

    // An answer for a folder already left is dropped.
    h.open("C:\\b", vec![]);
    let for_b = h.take_effects().io(tab, Slot::FreeSpace);
    h.open("D:\\c", vec![]);
    let for_c = h.take_effects().io(tab, Slot::FreeSpace);
    h.reply(for_b, Reply::FreeSpace(Some((GIB, 2 * GIB))));
    assert_eq!(h.view().status.right, "");
    h.reply(for_c, Reply::FreeSpace(Some((2 * GIB, 4 * GIB))));
    assert_eq!(h.view().status.right, "여유 공간 2.0 GB");
}

/// §18.2, B-4: a failed open asks nothing and leaves the previous drive's text where it was.
#[test]
fn s03_18_2_a_failed_open_keeps_the_previous_free_space() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![]);
    let asked = h.take_effects().io(tab, Slot::FreeSpace);
    h.reply(asked, Reply::FreeSpace(Some((GIB, 2 * GIB))));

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
    assert_eq!(h.take_effects().count(tab, Slot::FreeSpace), 0);
    assert_eq!(h.view().status.right, "여유 공간 1.0 GB");
}
