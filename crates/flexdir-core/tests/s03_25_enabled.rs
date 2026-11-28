//! Spec 03 §25: when each command can run, as the toolbar shows it and as running it finds,
//! and its "async" column (spec 03 §2.8, 04 §13).
use flexdir_core::command::{spec, Command, Extend};
use flexdir_core::effect::{Failure, Job, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Target};
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::view::{ButtonAction, ToolItemView};
use flexdir_core::viewmode::{Move, ViewMode};

use Command as C;

/// Enabled state of the active pane's toolbar button for `cmd`.
fn button(h: &Harness, cmd: Command) -> Option<bool> {
    let view = h.view();
    let pane = view.panes.into_iter().find(|p| p.active)?;
    pane.toolbar.into_iter().find_map(|item| match item {
        ToolItemView::Button { button, .. } if button.action == ButtonAction::Run(cmd) => {
            Some(button.enabled)
        }
        _ => None,
    })
}

/// The 실행 가능 column for the rows with a condition (the toolbar greys these, 05 3-2).
#[test]
fn s03_25_conditions_of_the_toolbar_buttons() {
    let mut h = Harness::new();
    assert_eq!(button(&h, C::GoBack), Some(false));
    assert_eq!(button(&h, C::GoForward), Some(false));
    assert_eq!(button(&h, C::GoUp), Some(false), "no folder");
    assert_eq!(button(&h, C::Refresh), Some(true));
    assert_eq!(button(&h, C::OpenInEditor), Some(false), "no editor found");
    assert_eq!(
        button(&h, C::OpenInTerminal),
        Some(false),
        "no terminal found"
    );
    h.open("C:\\a", vec![dir("b")]);
    assert_eq!(button(&h, C::GoUp), Some(true));
    h.open("C:\\a\\b", vec![]);
    assert_eq!(button(&h, C::GoBack), Some(true));
    h.command(C::GoBack, Target::Active);
    h.serve(vec![dir("b")]);
    assert_eq!(button(&h, C::GoForward), Some(true));
    assert_eq!(button(&h, C::GoBack), Some(false));
    h.open("C:\\", vec![]);
    assert_eq!(
        button(&h, C::GoUp),
        Some(false),
        "a drive root has no parent"
    );
}

/// The selection rows: copy, cut and delete need one item or more, rename exactly one; the
/// others are always runnable.
#[test]
fn s03_25_selection_conditions() {
    #[rustfmt::skip]
    const CASES: &[(Command, [bool; 3])] = &[
        //                 selected: 0     1     2
        (C::Copy,           [false, true, true]),
        (C::Cut,            [false, true, true]),
        (C::Delete,         [false, true, true]),
        (C::BeginRename,    [false, true, false]),
        (C::Paste,          [true, true, true]),
        (C::NewFolder,      [true, true, true]),
        (C::CancelRename,   [true, true, true]),
        (C::SelectAll,      [true, true, true]),
        (C::ToggleFocused,  [true, true, true]),
        (C::OpenFocused,    [true, true, true]),
        (C::MoveFocus(Move::Down, Extend::Range), [true, true, true]),
        (C::Refresh,        [true, true, true]),
        (C::SortBy(SortKey::Size), [true, true, true]),
        (C::GroupBy(None),  [true, true, true]),
        (C::ViewAs(ViewMode::List), [true, true, true]),
    ];
    let selections: [&[&str]; 3] = [&[], &["a"], &["a", "b"]];
    for &(cmd, expected) in CASES {
        for (k, names) in selections.iter().enumerate() {
            let mut h = Harness::new();
            h.open("C:\\w", vec![file("a", 1), file("b", 1)]);
            h.select(names);
            assert_eq!(
                h.enabled(cmd, Target::Active),
                expected[k],
                "{cmd:?} with {names:?}"
            );
        }
    }
}

/// The 비동기 column: these do not run again while their previous run goes on.
#[test]
fn s03_25_async_commands_are_not_reentrant() {
    #[rustfmt::skip]
    const ASYNC: &[(Command, bool)] = &[
        (C::GoBack, true), (C::GoForward, true), (C::GoUp, true), (C::Refresh, true),
        (C::MoveFocus(Move::Down, Extend::Move), false), (C::ToggleFocused, false),
        (C::OpenFocused, true), (C::SelectAll, false),
        (C::OpenInEditor, true), (C::OpenInTerminal, true),
        (C::SortBy(SortKey::Name), true), (C::GroupBy(None), true), (C::ViewAs(ViewMode::Tiles), true),
        (C::Copy, false), (C::Cut, false), (C::Paste, true), (C::Delete, true),
        (C::NewFolder, true), (C::BeginRename, false), (C::CancelRename, false),
        // spec 04 §13
        (C::CopyToOther, true), (C::MoveToOther, true), (C::OpenOther, true),
        (C::CloseTab, true), (C::SendTab, true), (C::PinCurrentFolder, true),
        (C::FavPin, true), (C::FavUnpin, true), (C::FavUp, true), (C::FavDown, true),
        (C::CheckUpdate, true), (C::TestTerminal, true),
    ];
    for &(cmd, async_) in ASYNC {
        assert_eq!(spec(cmd).non_reentrant, async_, "{cmd:?}");
    }
}

/// 실행 순간 아무 일도 안 하는 경우: a run finds its condition again. A paste that ran
/// keeps paste disabled until the clipboard answered and the copy ended.
#[test]
fn s03_25_a_running_paste_stays_disabled() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a", 1)]);
    let tab = h.active_tab();
    h.take_effects();
    h.command(C::Paste, Target::Active);
    let read = h.take_effects().io(tab, Slot::FileOp);
    assert!(!h.enabled(C::Paste, Target::Active));
    h.reply(
        read,
        Reply::Paste {
            paths: vec![flexdir_core::testing::loc("C:\\x\\y")],
            cut: false,
        },
    );
    let copy = h.take_effects().io(tab, Slot::FileOp);
    assert!(
        !h.enabled(C::Paste, Target::Active),
        "the copy is part of the paste"
    );
    h.reply(copy, Reply::End(Ok(())));
    assert!(h.enabled(C::Paste, Target::Active));
}

fn open_asked(h: &mut Harness) -> Option<String> {
    let tab = h.active_tab();
    let fx = h.take_effects();
    fx.try_io(tab, Slot::ViewState)?;
    match fx.job(tab, Slot::ViewState) {
        Job::LoadFolderView(at) => Some(at.display().to_display()),
        _ => None,
    }
}

/// §2.8, the 주소 열기 row: while the open an address started is still going, Enter in the
/// address box (and a breadcrumb click) is not taken again.
#[test]
fn s03_25_an_address_is_not_opened_again_while_its_open_runs() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    let submit = |h: &mut Harness, text: &str| {
        h.input(Input::AddressSubmit {
            tab,
            text: text.into(),
        })
    };
    submit(&mut h, "C:\\slow");
    assert_eq!(open_asked(&mut h).as_deref(), Some("C:\\slow"));
    submit(&mut h, "C:\\other");
    assert_eq!(open_asked(&mut h), None, "the first open is still going");

    h.serve(vec![file("a", 1)]);
    h.take_effects();
    submit(&mut h, "C:\\other");
    assert_eq!(open_asked(&mut h).as_deref(), Some("C:\\other"));

    // Another command's open replaces it, and the address is taken again.
    h.command(C::Refresh, Target::Active);
    h.take_effects();
    submit(&mut h, "C:\\third");
    assert_eq!(open_asked(&mut h).as_deref(), Some("C:\\third"));
}

/// §2.6, §2.8: the climb out of a vanished folder is part of the run that opened it. `뒤로`
/// stays disabled until the parent is listed.
#[test]
fn s03_25_the_not_found_climb_belongs_to_the_command_that_opened() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    h.open("C:\\b\\gone", vec![]);
    h.open("C:\\c", vec![]);
    h.command(C::GoBack, Target::Active);
    assert!(!h.enabled(C::GoBack, Target::Active));
    let en = h.answer_view(None);
    let gone = Failure::Location {
        kind: ErrorKind::NotFound,
        at: loc("C:\\b\\gone"),
        code: 0,
    };
    h.reply(en, Reply::End(Err(gone)));
    assert_eq!(open_asked(&mut h).as_deref(), Some("C:\\b"));
    assert!(
        !h.enabled(C::GoBack, Target::Active),
        "the parent is still being opened"
    );
    h.serve(vec![]);
    assert!(h.enabled(C::GoBack, Target::Active));
}

/// The 그룹 변경 row is always runnable; only its dropdown greys outside Details (05 3-2).
#[test]
fn s03_25_group_by_runs_in_any_view() {
    let mut h = Harness::new();
    h.command(C::ViewAs(ViewMode::Tiles), Target::Active);
    assert!(h.enabled(C::GroupBy(Some(SortKey::Type)), Target::Active));
}
