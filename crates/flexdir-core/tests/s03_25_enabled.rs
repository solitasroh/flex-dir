//! Spec 03 §25: when each command can run, as the toolbar shows it and as running it finds,
//! and its "async" column (spec 03 §2.8, 04 §13).
use flexdir_core::command::{spec, Command, Extend};
use flexdir_core::effect::{Reply, Slot};
use flexdir_core::msg::Target;
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{dir, file, Harness};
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

/// The 그룹 변경 row is always runnable; only its dropdown greys outside Details (05 3-2).
#[test]
fn s03_25_group_by_runs_in_any_view() {
    let mut h = Harness::new();
    h.command(C::ViewAs(ViewMode::Tiles), Target::Active);
    assert!(h.enabled(C::GroupBy(Some(SortKey::Type)), Target::Active));
}
