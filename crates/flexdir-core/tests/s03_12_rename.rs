//! Spec 03 §12 and 05 이름 편집기: where a rename starts, what the editor preselects, how
//! a commit is judged, and what its reply leaves.
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::{Failure, FileOp, Job, Reply, Slot, UiAction};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Target};
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::update::files::rename_selection;

/// 이름 편집기 초기 선택 범위 (UTF-16 units).
#[test]
fn s03_12_2_initial_selection() {
    #[rustfmt::skip]
    const CASES: &[(&str, bool, (usize, usize))] = &[
        ("report.txt", false, (0, 6)),
        ("a.tar.gz", false, (0, 5)),
        ("noextension", false, (0, 11)),
        (".gitignore", false, (0, 10)),
        ("trailing.", false, (0, 8)),
        ("", false, (0, 0)),
        ("Documents", true, (0, 9)),
        ("folder.v2", true, (0, 9)),
    ];
    for &(name, is_dir, expected) in CASES {
        let units: Vec<u16> = name.encode_utf16().collect();
        assert_eq!(
            rename_selection(&units, is_dir),
            expected,
            "{name} dir={is_dir}"
        );
    }
}

fn opened() -> Harness {
    let mut h = Harness::new();
    h.open(
        "C:\\w",
        vec![dir("폴더.v2"), file("a.txt", 1), file("보고서.txt", 1)],
    );
    h.take_effects();
    h
}

fn f2(h: &mut Harness) {
    h.key(Zone::List, Mods::default(), Vk::f(2), None);
}

/// The editor gets the current name and the range to preselect, in the UTF-8 byte offsets
/// the screen's text input takes.
#[test]
fn s03_12_1_f2_opens_the_editor_on_the_one_selected_item() {
    let mut h = opened();
    let tab = h.active_tab();
    f2(&mut h);
    assert!(h.area().rename.is_none(), "nothing selected");

    h.select(&["보고서.txt"]);
    h.take_effects();
    f2(&mut h);
    let fx = h.take_effects();
    assert!(fx
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusRenameEditor(t) if *t == tab)));
    let editor = h.area().rename.expect("open");
    assert_eq!(editor.text, "보고서.txt");
    assert_eq!(editor.select, (0, "보고서".len()));
    let renaming: Vec<bool> = h.area().cells.iter().map(|c| c.renaming).collect();
    assert_eq!(renaming, [false, false, true]);

    h.command(Command::CancelRename, Target::Active);
    h.select(&["폴더.v2"]);
    f2(&mut h);
    assert_eq!(h.area().rename.expect("open").select, (0, "폴더.v2".len()));

    h.command(Command::CancelRename, Target::Active);
    h.select(&["a.txt", "폴더.v2"]);
    f2(&mut h);
    assert!(h.area().rename.is_none(), "two selected");
}

fn commit(h: &mut Harness, text: &str) {
    let tab = h.active_tab();
    h.input(Input::RenameCommit {
        tab,
        text: text.into(),
    });
}

fn renaming_a() -> Harness {
    let mut h = opened();
    h.select(&["a.txt"]);
    f2(&mut h);
    h.take_effects();
    h
}

/// §12.4 steps 3-4: an unchanged or blank name is a plain cancel; a name the folder cannot
/// hold says why, without the error status, and asks for nothing.
#[test]
fn s03_12_4_names_that_are_not_sent() {
    #[rustfmt::skip]
    const CASES: &[(&str, Option<&str>)] = &[
        ("a.txt", None),
        ("A.TXT", None),
        ("", None),
        ("   ", None),
        ("a/b", Some("이름에 '\\' 나 '/' 를 쓸 수 없습니다 — a/b")),
        ("a\\b", Some("이름에 '\\' 나 '/' 를 쓸 수 없습니다 — a\\b")),
        (".", Some("이름으로 쓸 수 없습니다 — .")),
        ("..", Some("이름으로 쓸 수 없습니다 — ..")),
        ("a:b", Some("이름에 쓸 수 없는 문자가 있습니다: \\ / : * ? \" < > | — a:b")),
        ("a?", Some("이름에 쓸 수 없는 문자가 있습니다: \\ / : * ? \" < > | — a?")),
        ("a\u{1}", Some("이름에 쓸 수 없는 문자가 있습니다: \\ / : * ? \" < > | — a\u{1}")),
        // derived: the name is shown as typed, spaces included
        (" x/ ", Some("이름에 '\\' 나 '/' 를 쓸 수 없습니다 —  x/ ")),
    ];
    for &(text, message) in CASES {
        let mut h = renaming_a();
        let tab = h.active_tab();
        commit(&mut h, text);
        let fx = h.take_effects();
        assert_eq!(fx.count(tab, Slot::FileOp), 0, "{text:?}");
        assert!(h.area().rename.is_none(), "{text:?}: the editor closes");
        assert!(
            fx.ui().iter().any(|a| matches!(a, UiAction::FocusList(_))),
            "{text:?}"
        );
        let expected = message.map_or("3개 중 1개 선택 · 1 KB".to_string(), str::to_string);
        assert_eq!(h.status(), expected, "{text:?}");
        assert!(!h.view().status.error, "{text:?}");
    }
}

/// §12.4 거부 규칙: a trailing dot or space, a reserved device name and the length are not
/// checked here; the shell answers for those.
#[test]
fn s03_12_4_names_the_pane_does_not_check() {
    for text in ["a.", "a ", "CON", "nul.txt", &"x".repeat(300)] {
        let mut h = renaming_a();
        let tab = h.active_tab();
        commit(&mut h, text);
        let fx = h.take_effects();
        assert!(
            matches!(fx.job(tab, Slot::FileOp), Job::FileOp(FileOp::Rename { new_name, .. }) if String::from_utf16_lossy(new_name) == text),
            "{text:?}"
        );
    }
}

/// §12.4 steps 5-6: the rename goes to the file operation as typed; the list waits for the
/// watch, and a failure is a status line.
#[test]
fn s03_12_4_a_good_name_is_sent_and_the_list_waits() {
    let mut h = renaming_a();
    let tab = h.active_tab();
    commit(&mut h, "b .txt");
    let fx = h.take_effects();
    match fx.job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Rename { item, new_name }) => {
            assert_eq!(*item, loc("C:\\w\\a.txt"));
            assert_eq!(String::from_utf16_lossy(new_name), "b .txt");
        }
        _ => panic!("a rename"),
    }
    let op = fx.io(tab, Slot::FileOp);
    h.reply(op, Reply::End(Ok(())));
    assert_eq!(h.names(), ["폴더.v2", "a.txt", "보고서.txt"]);

    let mut h = renaming_a();
    commit(&mut h, "c.txt");
    let op = h.take_effects().io(tab, Slot::FileOp);
    h.reply(
        op,
        Reply::End(Err(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("C:\\w\\a.txt"),
            code: 5,
        })),
    );
    assert_eq!(h.status(), "액세스가 거부되었습니다 — C:\\w\\a.txt");
    assert!(!h.view().status.error);
    assert_eq!(h.names(), ["폴더.v2", "a.txt", "보고서.txt"]);
}

/// §12.3 and 05 포커스 규칙: Esc cancels and gives the list its focus back; losing focus
/// cancels and moves nothing.
#[test]
fn s03_12_3_cancelling() {
    let mut h = renaming_a();
    let tab = h.active_tab();
    h.key(Zone::RenameEditor, Mods::default(), Vk::ESCAPE, None);
    assert!(h.area().rename.is_none());
    assert!(h
        .take_effects()
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusList(t) if *t == tab)));

    let mut h = renaming_a();
    h.input(Input::RenameFocusLost { tab });
    assert!(h.area().rename.is_none());
    assert!(h.take_effects().ui().is_empty());
    commit(&mut h, "late.txt");
    assert_eq!(
        h.take_effects().count(tab, Slot::FileOp),
        0,
        "nothing is being renamed"
    );
}

/// The editor swallows Delete, so the window's Delete does not recycle the file.
#[test]
fn s03_12_2_delete_in_the_editor_deletes_no_file() {
    let mut h = renaming_a();
    h.key(Zone::RenameEditor, Mods::default(), Vk::DELETE, None);
    h.key(Zone::RenameEditor, Mods::default(), Vk::f(5), None);
    assert!(h.take_effects().is_empty());
    assert!(h.area().rename.is_some());
}
