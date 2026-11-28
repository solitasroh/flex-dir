//! Spec 04 §1-§2: changing the split, folding and unfolding panes, closing a pane, the
//! splitter ratios, the active pane and the "other" pane.
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::{Job, Reply, Slot};
use flexdir_core::msg::{Axis, Input, Target};
use flexdir_core::state::{PaneId, TabId};
use flexdir_core::testing::{file, loc, Harness};

fn split(h: &mut Harness, n: u8) {
    h.command(Command::SetSplit(n), Target::Active);
}

fn panes(h: &Harness) -> Vec<PaneId> {
    h.view().panes.iter().map(|p| p.id).collect()
}

fn active(h: &Harness) -> usize {
    let view = h.view();
    view.panes
        .iter()
        .position(|p| p.active)
        .expect("one active")
}

fn tab_of(h: &Harness, pane: usize) -> TabId {
    let view = h.view();
    let pane = &view.panes[pane];
    pane.tabs
        .iter()
        .find(|t| t.active)
        .expect("an active tab")
        .id
}

/// Clicks the pane's active tab: the pane becomes the active one.
fn go(h: &mut Harness, pane: usize) {
    let tab = tab_of(h, pane);
    h.command(Command::ActivateTab, Target::Tab(tab));
}

/// Folder shown by the pane's active tab, read off its address cells.
fn folder(h: &Harness, pane: usize) -> Option<String> {
    let view = h.view();
    view.panes[pane]
        .address
        .segments
        .last()
        .map(|s| s.1.clone())
}

/// A window split in `n`, every pane showing its own folder `C:\p<slot>`.
fn opened(n: u8) -> Harness {
    let mut h = Harness::new();
    h.open("C:\\p0", vec![file("a", 1)]);
    split(&mut h, n);
    for pane in 1..usize::from(n) {
        go(&mut h, pane);
        h.size_area();
        h.serve(vec![]);
        h.open(&format!("C:\\p{pane}"), vec![file("a", 1)]);
    }
    go(&mut h, 0);
    h.take_effects();
    h
}

/// §1.2: the request is cut to 1..4; the same count is nothing.
#[test]
fn s04_1_2_split_count_is_clamped() {
    // -3 has no place in a `u8`; the layout table covers it (s04_01_split).
    #[rustfmt::skip]
    const CASES: &[(u8, u8)] = &[
        (0, 1),
        (5, 4),
        (1, 1),
        (2, 2),
        (3, 3),
        (4, 4),
    ];
    for &(asked, shown) in CASES {
        let mut h = Harness::new();
        split(&mut h, asked);
        assert_eq!(h.view().split, shown, "asked {asked}");
        assert_eq!(h.view().panes.len(), usize::from(shown), "asked {asked}");
        assert_eq!(
            h.view().status.split,
            format!("{shown}분할"),
            "asked {asked}"
        );
    }
    let mut h = opened(2);
    split(&mut h, 2);
    assert!(h.take_effects().is_empty(), "the same count does nothing");
}

/// §1.3: a pane that never existed copies the active pane: its tab's folder to open, and
/// default column widths, not the active pane's.
#[test]
fn s04_1_3_a_new_pane_copies_the_active_pane() {
    let mut h = Harness::new();
    h.open("C:\\Docs", vec![file("a", 1)]);
    let first = h.active_pane();
    h.input(Input::ColumnDrag {
        pane: first,
        column: 0,
        width: 500.0,
    });
    h.take_effects();
    split(&mut h, 2);
    let new_tab = tab_of(&h, 1);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(new_tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\Docs")),
        "the folder opens when the pane comes on screen"
    );
    assert_eq!(active(&h), 0, "growing does not move the active pane");
    go(&mut h, 1);
    h.serve(vec![]);
    assert_eq!(folder(&h, 1).as_deref(), Some("C:\\Docs"));
    let view = h.view();
    assert_eq!(view.panes[0].columns, Some([500.0, 90.0, 120.0, 140.0]));
    assert_eq!(view.panes[1].columns, Some([320.0, 90.0, 120.0, 140.0]));
}

/// §1.4: shrinking folds, it does not close. The folded pane lets its watch go and comes
/// back with its folder, selection and tabs; unfolding rereads once.
#[test]
fn s04_1_4_folding_keeps_the_pane_alive() {
    let mut h = opened(2);
    go(&mut h, 1);
    h.select(&["a"]);
    let folded = tab_of(&h, 1);
    h.take_effects();

    split(&mut h, 1);
    let fx = h.take_effects();
    assert!(
        fx.cancels(folded, Slot::Watch),
        "the folded pane's watch is let go"
    );
    assert_eq!(fx.count(folded, Slot::ViewState), 0);
    assert_eq!(panes(&h).len(), 1);
    assert_eq!(
        active(&h),
        0,
        "the active pane was folded: the visible one takes over"
    );

    split(&mut h, 2);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(folded, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\p1")),
        "the same pane comes back and rereads its folder"
    );
    go(&mut h, 1);
    h.serve(vec![file("a", 1)]);
    assert_eq!(h.selected(), ["a"], "its selection is still there");
}

/// §1.2-4: when the active pane is folded, the most recently active visible pane takes over.
#[test]
fn s04_1_2_folding_the_active_pane_moves_to_the_most_recent_visible() {
    let mut h = opened(4);
    for pane in [1, 3, 2] {
        go(&mut h, pane);
    }
    split(&mut h, 2);
    assert_eq!(active(&h), 1, "2 and 3 fold; 1 was active after 0");
}

/// §1.5: the closed pane leaves and the last pane takes its cell; a single split has nothing
/// to close.
#[test]
fn s04_1_5_closing_a_pane_swaps_it_with_the_last() {
    let mut h = opened(3);
    let before = panes(&h);
    h.command(Command::ClosePane, Target::Pane(before[0]));
    assert_eq!(panes(&h), [before[2], before[1]]);
    assert_eq!(folder(&h, 0).as_deref(), Some("C:\\p2"));

    split(&mut h, 3);
    assert_eq!(
        panes(&h),
        [before[2], before[1], before[0]],
        "it comes back last"
    );

    let mut h = opened(1);
    let only = panes(&h);
    h.command(Command::ClosePane, Target::Active);
    assert_eq!(panes(&h), only);
    assert!(h.take_effects().is_empty());
}

/// §1.6: `여기서 분할` adds one pane and stops at four; both rows hide when they cannot act.
#[test]
fn s04_1_6_split_once_and_the_menu_rows() {
    let mut h = Harness::new();
    let rows = |h: &Harness| -> Vec<String> {
        let tab = h.active_tab();
        let menu = h.menu(flexdir_core::command::MenuId::Tab, Target::Tab(tab));
        menu.into_iter().map(|(label, _, _)| label).collect()
    };
    assert!(rows(&h).contains(&"여기서 분할".to_string()));
    assert!(!rows(&h).contains(&"이 페인 닫기".to_string()));
    for shown in 2..=4 {
        h.command(Command::SplitOnce, Target::Active);
        assert_eq!(h.view().split, shown);
    }
    h.command(Command::SplitOnce, Target::Active);
    assert_eq!(h.view().split, 4);
    assert!(!rows(&h).contains(&"여기서 분할".to_string()));
    assert!(rows(&h).contains(&"이 페인 닫기".to_string()));

    let checked: Vec<(String, bool)> = h
        .menu(flexdir_core::command::MenuId::Split, Target::Active)
        .into_iter()
        .map(|(label, checked, _)| (label, checked))
        .collect();
    assert_eq!(
        checked,
        [
            ("1분할".to_string(), false),
            ("2분할".to_string(), false),
            ("3분할".to_string(), false),
            ("4분할".to_string(), true),
        ]
    );
}

/// §1.7: a ratio is what the drag measured, cut to 0.15..0.85; a drag that measured nothing
/// is the middle. Each splitter moves only its own axis.
#[test]
fn s04_1_7_splitter_ratios() {
    // (before, after) measured at the end of the drag -> ratio. The table's NaN row cannot
    // come from a drag: a non-finite measure reads as 0.5 (the last row).
    #[rustfmt::skip]
    const CASES: &[(f32, f32, f32)] = &[
        (1.0,   99.0,  0.15),  // 0.01
        (0.0,   100.0, 0.15),  // 0.0
        (15.0,  85.0,  0.15),
        (50.0,  50.0,  0.5),
        (700.0, 300.0, 0.7),
        (85.0,  15.0,  0.85),
        (99.0,  1.0,   0.85),  // 0.99
        (1.0,   3.0,   0.25),
        (0.0,   0.0,   0.5),
    ];
    for &(before, after, ratio) in CASES {
        let mut h = Harness::new();
        h.input(Input::SplitterDragEnd {
            axis: Axis::Columns,
            before,
            after,
        });
        let view = h.view();
        assert!((view.col_ratio - ratio).abs() < 1e-6, "{before}/{after}");
        assert_eq!(view.row_ratio, 0.5, "{before}/{after}: the row ratio stays");
        h.input(Input::SplitterDragEnd {
            axis: Axis::Rows,
            before,
            after,
        });
        assert!(
            (h.view().row_ratio - ratio).abs() < 1e-6,
            "{before}/{after}"
        );
    }
}

/// §2.1: a folded or unknown pane cannot become active; activating the active one is nothing;
/// no selection moves.
#[test]
fn s04_2_1_activating_a_pane() {
    let mut h = opened(2);
    h.select(&["a"]);
    go(&mut h, 1);
    assert_eq!(active(&h), 1);
    go(&mut h, 0);
    assert_eq!(h.selected(), ["a"], "the pane left keeps its selection");

    let folded = tab_of(&h, 1);
    split(&mut h, 1);
    h.command(Command::ActivateTab, Target::Tab(folded));
    assert_eq!(active(&h), 0, "a folded pane is not activated");
    h.command(Command::ActivateTab, Target::Tab(TabId(9_999)));
    assert_eq!(active(&h), 0);
}

/// §2.2: Tab and F6 go to the next pane in screen order and wrap; nothing in a single split.
#[test]
fn s04_2_2_pane_switch_keys() {
    let mut h = opened(3);
    let mut seen = Vec::new();
    for vk in [Vk::TAB, Vk::f(6), Vk::TAB] {
        h.key(Zone::List, Mods::default(), vk, None);
        seen.push(active(&h));
    }
    assert_eq!(seen, [1, 2, 0]);

    let mut h = opened(1);
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    assert_eq!(active(&h), 0);
    assert!(h.take_effects().is_empty());
}

/// §2.3: the other pane is the most recently used visible pane that is not the active one.
/// A pane never visited ranks by its number; the other pane's folder is what `Ctrl+Alt+O`
/// opens.
#[test]
fn s04_2_3_the_other_pane_follows_recent_use() {
    let other = |h: &mut Harness| -> Option<String> {
        h.take_effects();
        h.command(Command::OpenOther, Target::Active);
        let tab = h.active_tab();
        let fx = h.take_effects();
        fx.try_io(tab, Slot::ViewState)
            .map(|_| match fx.job(tab, Slot::ViewState) {
                Job::LoadFolderView(l) => l.display().to_display(),
                _ => unreachable!(),
            })
    };

    let mut h = opened(2);
    assert_eq!(
        other(&mut h).as_deref(),
        Some("C:\\p1"),
        "2 panes, 0 active"
    );

    let mut h = opened(4);
    for pane in [1, 2, 0] {
        go(&mut h, pane);
    }
    assert_eq!(other(&mut h).as_deref(), Some("C:\\p2"), "after 1, 2, 0");

    let mut h = opened(3);
    for pane in [2, 0] {
        go(&mut h, pane);
    }
    split(&mut h, 2);
    assert_eq!(
        other(&mut h).as_deref(),
        Some("C:\\p1"),
        "2 is folded and skipped"
    );

    let mut h = opened(1);
    assert_eq!(other(&mut h), None, "a single pane has no other");
}

/// §2.4: `Ctrl+Alt+O` moves the active tab to the other pane's folder, with history; the
/// other pane does not move. A tab that only holds a folder to open counts as having none.
#[test]
fn s04_2_4_open_the_other_panes_folder() {
    let mut h = opened(2);
    h.key(
        Zone::List,
        Mods {
            ctrl: true,
            alt: true,
            ..Mods::default()
        },
        Vk::letter(b'O'),
        None,
    );
    h.serve(vec![]);
    assert_eq!(folder(&h, 0).as_deref(), Some("C:\\p1"));
    assert_eq!(folder(&h, 1).as_deref(), Some("C:\\p1"));
    h.command(Command::GoBack, Target::Active);
    h.serve(vec![]);
    assert_eq!(folder(&h, 0).as_deref(), Some("C:\\p0"), "back returns");

    // The new pane's tab has not opened its folder yet.
    let mut h = Harness::new();
    h.open("C:\\p0", vec![]);
    split(&mut h, 2);
    h.take_effects();
    h.command(Command::OpenOther, Target::Active);
    let tab = h.active_tab();
    assert_eq!(h.take_effects().count(tab, Slot::ViewState), 0);
}

/// §2.5: a mouse back button moves the active tab of the pane under the pointer and makes
/// that pane active, even with nowhere to go; outside any pane it moves the active tab.
#[test]
fn s04_2_5_mouse_navigation_buttons() {
    let mut h = opened(2);
    let ids = panes(&h);
    h.input(Input::NavButton {
        pane: Some(ids[1]),
        forward: false,
    });
    assert_eq!(active(&h), 1);
    let tab = tab_of(&h, 1);
    assert_eq!(
        h.take_effects().count(tab, Slot::ViewState),
        1,
        "p1 goes back"
    );

    let mut h = opened(2);
    let ids = panes(&h);
    h.input(Input::NavButton {
        pane: Some(ids[1]),
        forward: true,
    });
    assert_eq!(active(&h), 1, "active even at the end of its history");

    let mut h = opened(2);
    h.open("C:\\p0\\sub", vec![]);
    h.take_effects();
    h.input(Input::NavButton {
        pane: None,
        forward: false,
    });
    assert_eq!(active(&h), 0);
    let tab = tab_of(&h, 0);
    assert_eq!(h.take_effects().count(tab, Slot::ViewState), 1);
}

/// §1.4: a tab switch still waiting for the leaving tab's watch is dropped when its pane
/// folds, and the pane's tab opens when the pane comes back.
#[test]
fn s04_1_4_folding_drops_a_waiting_activation() {
    let mut h = opened(2);
    go(&mut h, 1);
    let first = tab_of(&h, 1);
    h.take_effects();
    h.command(Command::NewTab, Target::Active);
    let second = tab_of(&h, 1);
    let let_go = h.take_effects().released(first).expect("the tab left");
    split(&mut h, 1);
    h.reply(let_go, Reply::Released);
    assert_eq!(
        h.take_effects().count(second, Slot::ViewState),
        0,
        "nothing opens in a folded pane"
    );
    split(&mut h, 2);
    assert_eq!(h.take_effects().count(second, Slot::ViewState), 1);
}
