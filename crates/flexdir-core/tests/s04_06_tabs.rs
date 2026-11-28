//! Spec 04 §6: tabs. A tab is named here by the folder it shows (`C:\A` is tab `A`); list
//! order is read from what a save would write, drawing order from the strip.
use flexdir_core::command::{Command, MenuId, Mods, Vk, Zone};
use flexdir_core::effect::{Job, Reply, Slot};
use flexdir_core::msg::{Input, Target};
use flexdir_core::settings::{Settings, StartMode};
use flexdir_core::state::TabId;
use flexdir_core::testing::{file, loc, Harness};

const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};
const CTRL_SHIFT: Mods = Mods {
    ctrl: true,
    shift: true,
    alt: false,
};

/// `Ctrl+T`, then the new tab shows `C:\<name>`.
fn add(h: &mut Harness, name: &str) {
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    h.open(&format!("C:\\{name}"), vec![file("x", 1)]);
}

/// One pane with these tabs in list order, the last one active.
fn tabs(names: &[&str]) -> Harness {
    let mut h = Harness::new();
    h.open(&format!("C:\\{}", names[0]), vec![file("x", 1)]);
    for name in &names[1..] {
        add(&mut h, name);
    }
    h.take_effects();
    h
}

fn id(h: &Harness, name: &str) -> TabId {
    let view = h.view();
    let all = view.panes.iter().flat_map(|p| &p.tabs);
    all.into_iter()
        .find(|t| t.title == name)
        .unwrap_or_else(|| panic!("no tab {name}"))
        .id
}

fn on(h: &mut Harness, cmd: Command, name: &str) {
    let tab = id(h, name);
    h.command(cmd, Target::Tab(tab));
    h.finish_switch(vec![file("x", 1)]);
}

/// (tab names in list order, the active one) of pane `pane` as saved.
fn list(h: &mut Harness, pane: usize) -> (Vec<String>, String) {
    let saved = h.saved().panes.expect("tabs with folders");
    let names: Vec<String> = saved[pane]
        .tabs
        .iter()
        .map(|t| t.folder.name().to_display())
        .collect();
    let active = names[saved[pane].active].clone();
    (names, active)
}

fn drawn(h: &Harness, pane: usize) -> Vec<String> {
    let view = h.view();
    view.panes[pane]
        .tabs
        .iter()
        .map(|t| t.title.clone())
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// §6.4: a new tab stands right of the active one and is active at once.
#[test]
fn s04_6_4_a_new_tab_stands_right_of_the_active_tab() {
    let mut h = tabs(&["A", "B", "C"]);
    assert_eq!(list(&mut h, 0), (names(&["A", "B", "C"]), "C".to_string()));

    let mut h = tabs(&["A", "B"]);
    on(&mut h, Command::ActivateTab, "A");
    add(&mut h, "X");
    assert_eq!(list(&mut h, 0), (names(&["A", "X", "B"]), "X".to_string()));
}

/// §6.4: the new tab opens the folder being looked at, unless a fixed start folder is set.
#[test]
fn s04_6_4_a_new_tab_opens_the_start_folder() {
    // (start mode, fixed folder, folder the new tab opens)
    #[rustfmt::skip]
    const CASES: &[(StartMode, Option<&str>, &str)] = &[
        (StartMode::LastFolder, None,             "C:\\Now"),
        (StartMode::LastFolder, Some("D:\\Fixed"), "C:\\Now"),
        (StartMode::Fixed,      Some("D:\\Fixed"), "D:\\Fixed"),
        (StartMode::Fixed,      None,             "C:\\Now"),
    ];
    for &(mode, fixed, opens) in CASES {
        let settings = Settings {
            start_mode: mode,
            start_folder: fixed.map(loc),
            ..Settings::default()
        };
        let mut h = Harness::with_settings(settings);
        h.open("C:\\Now", vec![]);
        h.take_effects();
        h.command(Command::NewTab, Target::Active);
        h.finish_switch(vec![]);
        let tab = h.active_tab();
        let fx = h.take_effects();
        assert!(
            matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc(opens)),
            "{mode:?} {fixed:?}"
        );
        let chip = h.view().panes[0].tabs[1].clone();
        assert!(!chip.pinned && chip.active, "{mode:?} {fixed:?}");
    }
}

/// §6.5: `Ctrl+Tab` and its kin walk the list and wrap; one tab is nothing at all.
#[test]
fn s04_6_5_tab_keys_cycle_in_list_order() {
    #[rustfmt::skip]
    const KEYS: &[(Mods, Vk, &str)] = &[
        (CTRL,       Vk::TAB,   "A"),
        (CTRL,       Vk::NEXT,  "B"),
        (CTRL_SHIFT, Vk::TAB,   "A"),
        (CTRL,       Vk::PRIOR, "C"),
    ];
    let mut h = tabs(&["A", "B", "C"]);
    for &(mods, vk, active) in KEYS {
        h.key(Zone::List, mods, vk, None);
        h.finish_switch(vec![file("x", 1)]);
        assert_eq!(list(&mut h, 0).1, active, "{mods:?} {vk:?}");
    }

    let mut h = tabs(&["A"]);
    h.key(Zone::List, CTRL, Vk::TAB, None);
    assert!(h.take_effects().is_empty(), "not even a refresh");
}

/// §6.5: the tab that comes back kept its selection, and a click on the tab already in
/// front switches nothing.
#[test]
fn s04_6_5_a_tab_keeps_its_selection_in_the_background() {
    let mut h = tabs(&["A", "B"]);
    h.select(&["x"]);
    on(&mut h, Command::ActivateTab, "A");
    on(&mut h, Command::ActivateTab, "B");
    assert_eq!(h.selected(), ["x"]);
    h.take_effects();
    on(&mut h, Command::ActivateTab, "B");
    assert!(h.take_effects().is_empty());
}

/// §6.6: closing the active tab activates its left neighbour, or the right one for the
/// leftmost; closing a background tab leaves the active one.
#[test]
fn s04_6_6_which_tab_is_active_after_a_close() {
    #[rustfmt::skip]
    const CASES: &[(&str, &str, &str)] = &[
        ("B", "B", "A"),
        ("A", "A", "B"),
        ("B", "A", "B"),
    ];
    for &(active, close, then) in CASES {
        let mut h = tabs(&["A", "B"]);
        on(&mut h, Command::ActivateTab, active);
        on(&mut h, Command::CloseTab, close);
        let (left, now) = list(&mut h, 0);
        assert_eq!(left.len(), 1, "active {active}, close {close}");
        assert_eq!(now, then, "active {active}, close {close}");
    }
}

/// §6.6: the last tab and a pinned tab do not close, by any way in, and leave nothing to
/// bring back.
#[test]
fn s04_6_6_the_last_and_a_pinned_tab_stay() {
    let mut h = tabs(&["A"]);
    h.key(Zone::List, CTRL, Vk::letter(b'W'), None);
    assert_eq!(drawn(&h, 0), ["A"]);
    assert!(!h.view().panes[0].tabs[0].closable);

    let mut h = tabs(&["A", "B"]);
    on(&mut h, Command::TogglePin, "B");
    h.key(Zone::List, CTRL, Vk::letter(b'W'), None);
    on(&mut h, Command::CloseTab, "B");
    assert_eq!(list(&mut h, 0).0, ["A", "B"]);
    let chips = h.view().panes[0].tabs.clone();
    assert_eq!(
        chips.iter().map(|t| t.closable).collect::<Vec<_>>(),
        [false, true],
        "B is drawn first and has no close button"
    );
    h.key(Zone::List, CTRL_SHIFT, Vk::letter(b'T'), None);
    assert_eq!(list(&mut h, 0).0, ["A", "B"], "nothing was recorded");
}

/// §6.7: closing the other tabs goes from the right, so bringing them back one by one puts
/// each where it was; pinned tabs stay.
#[test]
fn s04_6_7_close_the_other_tabs() {
    let mut h = tabs(&["L0", "First", "Second"]);
    on(&mut h, Command::CloseOtherTabs, "L0");
    assert_eq!(list(&mut h, 0), (names(&["L0"]), "L0".to_string()));
    for _ in 0..2 {
        h.key(Zone::List, CTRL_SHIFT, Vk::letter(b'T'), None);
        h.finish_switch(vec![]);
    }
    assert_eq!(list(&mut h, 0).0, ["L0", "First", "Second"]);

    let mut h = tabs(&["A", "B", "C"]);
    on(&mut h, Command::TogglePin, "B");
    on(&mut h, Command::CloseOtherTabs, "C");
    assert_eq!(list(&mut h, 0).0, ["B", "C"]);
}

/// §6.7: "to the right" is by drawing order, where pinned tabs come first.
#[test]
fn s04_6_7_close_the_tabs_to_the_right() {
    let mut h = tabs(&["T0", "T1", "T2"]);
    on(&mut h, Command::TogglePin, "T1");
    assert_eq!(drawn(&h, 0), ["T1", "T0", "T2"]);
    on(&mut h, Command::CloseTabsToRight, "T1");
    assert_eq!(drawn(&h, 0), ["T1"]);

    let mut h = tabs(&["A", "B", "C"]);
    on(&mut h, Command::CloseTabsToRight, "C");
    assert_eq!(drawn(&h, 0), ["A", "B", "C"], "nothing right of the last");
}

/// §6.8: pinning changes the drawing order only; the list, and so the saved order, stays.
#[test]
fn s04_6_8_pinned_tabs_are_drawn_first() {
    #[rustfmt::skip]
    const CASES: &[(&[&str], &[&str])] = &[
        (&[],         &["A", "B", "C"]),
        (&["B"],      &["B", "A", "C"]),
        (&["C", "A"], &["A", "C", "B"]),
    ];
    for &(pins, order) in CASES {
        let mut h = tabs(&["A", "B", "C"]);
        for pin in pins {
            on(&mut h, Command::TogglePin, pin);
        }
        assert_eq!(drawn(&h, 0), order, "pinned {pins:?}");
        assert_eq!(list(&mut h, 0).0, ["A", "B", "C"], "pinned {pins:?}");
    }

    // The menu row names what a press does next; unpinning draws the tab where it was.
    let mut h = tabs(&["A", "B"]);
    let row = |h: &Harness| h.menu(MenuId::Tab, Target::Tab(id(h, "B")))[4].0.clone();
    assert_eq!(row(&h), "탭 고정");
    on(&mut h, Command::TogglePin, "B");
    assert_eq!(row(&h), "탭 고정 해제");
    on(&mut h, Command::TogglePin, "B");
    assert_eq!(drawn(&h, 0), ["A", "B"]);
}

/// §6.9, 03 §23: the title editor. Enter takes the text trimmed, blank goes back to the
/// folder's name, Esc and a lost focus cancel; a folder change does not touch the title.
#[test]
fn s04_6_9_renaming_a_tab() {
    // (typed, title after Enter)
    #[rustfmt::skip]
    const CASES: &[(&str, &str)] = &[
        ("Work",     "Work"),
        ("  Work  ", "Work"),
        ("",         "A"),
        ("   ",      "A"),
    ];
    for &(typed, title) in CASES {
        let mut h = tabs(&["A"]);
        let tab = h.active_tab();
        h.command(Command::RenameTab, Target::Tab(tab));
        assert!(h.view().panes[0].tabs[0].editing);
        h.input(Input::TitleCommit {
            tab,
            text: typed.into(),
        });
        let chip = h.view().panes[0].tabs[0].clone();
        assert!(!chip.editing);
        assert_eq!(chip.title, title, "{typed:?}");
        assert!(h.take_effects().is_empty(), "a title touches no storage");
    }

    let mut h = tabs(&["A"]);
    let tab = h.active_tab();
    h.input(Input::TitleCommit {
        tab,
        text: "Mine".into(),
    });
    h.command(Command::RenameTab, Target::Tab(tab));
    h.key(Zone::TabTitleEditor, Mods::default(), Vk::ESCAPE, None);
    h.key(Zone::TabTitleEditor, Mods::default(), Vk::ESCAPE, None);
    assert!(!h.view().panes[0].tabs[0].editing);
    h.open("C:\\Elsewhere", vec![]);
    assert_eq!(drawn(&h, 0), ["Mine"]);
    assert_eq!(
        h.view().panes[0].tabs[0].tooltip.as_deref(),
        Some("C:\\Elsewhere"),
        "the tooltip is the address"
    );
}

/// §6.10: ten closed tabs can come back, the newest first, each to its own place.
#[test]
fn s04_6_10_reopening_closed_tabs() {
    let all: Vec<String> = (0..=11).map(|i| format!("T{i}")).collect();
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    let mut h = tabs(&refs);
    for name in refs[1..].iter().rev() {
        on(&mut h, Command::CloseTab, name);
    }
    assert_eq!(drawn(&h, 0), ["T0"]);
    for _ in 0..12 {
        h.command(Command::ReopenTab, Target::Active);
        h.finish_switch(vec![]);
    }
    // T11 was closed first and fell off the record of ten.
    assert_eq!(list(&mut h, 0).0, refs[..11]);

    let mut h = tabs(&["A"]);
    h.command(Command::ReopenTab, Target::Active);
    assert!(h.take_effects().is_empty(), "nothing to bring back");
}

/// §6.10: a tab comes back to the pane it was closed in, which becomes active; if that pane
/// is folded, to the active pane.
#[test]
fn s04_6_10_a_reopened_tab_returns_to_its_pane() {
    let mut h = tabs(&["A", "B"]);
    on(&mut h, Command::TogglePin, "B");
    let b = id(&h, "B");
    h.input(Input::TitleCommit {
        tab: b,
        text: "Named".into(),
    });
    on(&mut h, Command::TogglePin, "Named");
    on(&mut h, Command::CloseTab, "Named");
    h.command(Command::SetSplit(2), Target::Active);
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    assert!(h.view().panes[1].active);
    h.command(Command::ReopenTab, Target::Active);
    h.finish_switch(vec![]);
    assert!(
        h.view().panes[0].active,
        "the pane it returned to is active"
    );
    assert_eq!(drawn(&h, 0), ["A", "Named"], "with its title");

    on(&mut h, Command::CloseTab, "Named");
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    h.command(Command::ClosePane, Target::Pane(h.view().panes[0].id));
    h.command(Command::ReopenTab, Target::Active);
    h.finish_switch(vec![]);
    assert_eq!(h.view().split, 1, "the split is not widened for it");
    assert!(drawn(&h, 0).contains(&"Named".to_string()));
}

/// §6.11: the copy stands right of its original and is active; only the folder follows.
#[test]
fn s04_6_11_duplicating_a_tab() {
    let mut h = tabs(&["T0", "T1", "T2"]);
    on(&mut h, Command::TogglePin, "T0");
    on(&mut h, Command::DuplicateTab, "T0");
    let (order, active) = list(&mut h, 0);
    assert_eq!(order, ["T0", "T0", "T1", "T2"]);
    assert_eq!(active, "T0");
    let chips = h.view().panes[0].tabs.clone();
    assert_eq!(
        chips.iter().filter(|t| t.pinned).count(),
        1,
        "the pin stays behind"
    );
    assert!(chips.iter().any(|t| t.active && !t.pinned));
}

type Names = &'static [&'static str];

/// §6.12: a tab moves to a drawing position inside its own group.
#[test]
fn s04_6_12_moving_a_tab_within_its_strip() {
    // (pinned, moved, to drawing position, list after, drawn after)
    #[rustfmt::skip]
    const CASES: &[(Names, &str, usize, Names, Names)] = &[
        (&[],         "1", 2, &["2", "3", "1"], &["2", "3", "1"]),
        (&[],         "3", 0, &["3", "1", "2"], &["3", "1", "2"]),
        (&["2"],      "3", 0, &["3", "1", "2"], &["2", "3", "1"]),
        (&["1", "2"], "1", 2, &["2", "1", "3"], &["2", "1", "3"]),
    ];
    for &(pins, moved, place, order, shown) in CASES {
        let mut h = tabs(&["1", "2", "3"]);
        for pin in pins {
            on(&mut h, Command::TogglePin, pin);
        }
        let from = drawn(&h, 0).iter().position(|t| t == moved).unwrap();
        // The drop names a gap; a gap right of the tab is one more than the place it gives.
        let gap = if place > from { place + 1 } else { place };
        let pane = h.active_pane();
        h.input(Input::TabDrop {
            tab: id(&h, moved),
            onto: pane,
            gap: Some(gap),
        });
        assert_eq!(
            list(&mut h, 0).0,
            order,
            "pinned {pins:?}, {moved} to {place}"
        );
        assert_eq!(drawn(&h, 0), shown, "pinned {pins:?}, {moved} to {place}");
    }
}

/// A two-pane window: `left` tabs in pane 0, `right` tabs in pane 1, pane 0 active.
fn two_panes(left: &[&str], right: &[&str]) -> Harness {
    let mut h = tabs(left);
    h.command(Command::SetSplit(2), Target::Active);
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    h.size_area();
    h.finish_switch(vec![]);
    h.open(&format!("C:\\{}", right[0]), vec![file("x", 1)]);
    for name in &right[1..] {
        add(&mut h, name);
    }
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    h.take_effects();
    h
}

/// §6.14: the tab moves right of the receiving pane's active tab and is active there; the
/// workspace's active pane does not change; a pane keeps its last tab.
#[test]
fn s04_6_14_sending_a_tab_to_another_pane() {
    let mut h = two_panes(&["K", "M"], &["R0", "R1"]);
    on(&mut h, Command::ActivateTab, "R0");
    h.key(Zone::List, Mods::default(), Vk::TAB, None);
    on(&mut h, Command::TogglePin, "M");
    h.select(&["x"]);
    on(&mut h, Command::SendTab, "M");
    assert_eq!(list(&mut h, 0).0, ["K"]);
    assert_eq!(
        list(&mut h, 1),
        (names(&["R0", "M", "R1"]), "M".to_string())
    );
    assert!(h.view().panes[0].active, "the sending pane stays active");
    let moved = h.view().panes[1]
        .tabs
        .iter()
        .find(|t| t.title == "M")
        .cloned();
    assert!(
        moved.is_some_and(|t| t.pinned),
        "a pinned tab arrives pinned"
    );

    on(&mut h, Command::SendTab, "K");
    assert_eq!(list(&mut h, 0).0, ["K"], "the last tab is not given away");

    // From a pane that is not active, the tab goes to the active pane.
    on(&mut h, Command::SendTab, "R1");
    assert_eq!(list(&mut h, 0).0, ["K", "R1"]);

    let mut h = tabs(&["A", "B"]);
    on(&mut h, Command::SendTab, "A");
    assert_eq!(list(&mut h, 0).0, ["A", "B"], "one pane: nowhere to send");
}

/// §6.13: a tab dropped on another pane's strip goes to that pane, whichever pane is "the
/// other".
#[test]
fn s04_6_13_dropping_a_tab_on_another_strip() {
    let mut h = two_panes(&["K", "M"], &["R0"]);
    let to = h.view().panes[1].id;
    h.input(Input::TabDrop {
        tab: id(&h, "K"),
        onto: to,
        gap: None,
    });
    h.finish_switch(vec![file("x", 1)]);
    assert_eq!(list(&mut h, 0).0, ["M"]);
    assert_eq!(list(&mut h, 1).0, ["R0", "K"]);
}

/// §6.15: the tab menu, in order. A row acts on the tab it was opened on without making
/// that tab's pane active.
#[test]
fn s04_6_15_the_tab_menu() {
    let mut h = two_panes(&["A"], &["R0"]);
    let tab = id(&h, "R0");
    let rows: Vec<String> = h
        .menu(MenuId::Tab, Target::Tab(tab))
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(
        rows,
        [
            "닫기",
            "다른 탭 모두 닫기",
            "오른쪽 탭 닫기",
            "복제",
            "탭 고정",
            "이름 바꾸기",
            "다른 페인으로 보내기",
            "여기서 분할",
            "이 페인 닫기",
        ]
    );
    on(&mut h, Command::DuplicateTab, "R0");
    assert!(h.view().panes[0].active);
    let copies = h.view().panes[1].tabs.clone();
    assert_eq!(copies.len(), 2);
    assert!(copies[1].active, "the copy is in front in its own pane");
}

/// §6.16: the strip shares its width among the tabs that are not pinned.
#[test]
fn s04_6_16_tab_widths_on_the_strip() {
    // (pinned, strip width, widths in drawing order)
    #[rustfmt::skip]
    const CASES: &[(&[bool], f32, &[f32])] = &[
        (&[false, false],        1000.0,        &[180.0, 180.0]),
        (&[false, false, false], 300.0,         &[296.0 / 3.0; 3]),
        (&[false, false, false], 200.0,         &[90.0, 90.0, 90.0]),
        (&[true, false, false],  1000.0,        &[28.0, 180.0, 180.0]),
        (&[true, true, true],    60.0,          &[28.0, 28.0, 28.0]),
        (&[true, false, false],  300.0,         &[28.0, 134.0, 134.0]),
        (&[false, false],        f32::INFINITY, &[180.0, 180.0]),
    ];
    for &(pinned, width, widths) in CASES {
        let all = ["A", "B", "C"];
        let mut h = tabs(&all[..pinned.len()]);
        for (name, _) in all.iter().zip(pinned).filter(|(_, &p)| p) {
            on(&mut h, Command::TogglePin, name);
        }
        let pane = h.active_pane();
        h.input(Input::TabStripWidth { pane, width });
        let chips = h.view().panes[0].tabs.clone();
        let got: Vec<f32> = chips.iter().map(|t| t.width).collect();
        assert_eq!(got, widths, "{pinned:?} in {width}");
    }
}

/// §6.16: the wheel scrolls an overflowing strip sideways; a tab that becomes active is
/// brought into view, and only then.
#[test]
fn s04_6_16_strip_scrolling() {
    let mut h = tabs(&["A", "B", "C", "D"]);
    let pane = h.active_pane();
    // Four tabs of 90 with gaps of 2 are 366 wide; 200 show.
    h.input(Input::TabStripWidth { pane, width: 200.0 });
    let x = |h: &Harness, name: &str| {
        let view = h.view();
        view.panes[0]
            .tabs
            .iter()
            .find(|t| t.title == name)
            .unwrap()
            .x
    };
    assert_eq!(
        x(&h, "D"),
        110.0,
        "the active tab's right end at the strip's"
    );
    h.input(Input::TabStripWheel { pane, delta: 120 });
    assert_eq!(x(&h, "A"), -46.0, "one notch up is 120 px to the left");
    h.input(Input::TabStripWheel { pane, delta: 240 });
    assert_eq!(x(&h, "A"), 0.0, "never past the first tab");
    h.input(Input::TabStripWheel { pane, delta: 100 });
    h.input(Input::TabStripWheel { pane, delta: -100 });
    assert_eq!(x(&h, "A"), 0.0, "less than a notch moves nothing");
    on(&mut h, Command::ActivateTab, "C");
    assert_eq!(x(&h, "C"), 110.0);
    h.input(Input::TabStripWidth {
        pane,
        width: 1_000.0,
    });
    assert_eq!(x(&h, "A"), 0.0, "a strip with room shows from its start");
}

/// §13: while a close waits for the closed tab's watch to end, the pane's close is not taken
/// again and every `×` of the pane is gone.
#[test]
fn s04_13_a_running_close_holds_the_panes_close() {
    let mut h = tabs(&["A", "B", "C"]);
    let c = id(&h, "C");
    h.command(Command::CloseTab, Target::Tab(c));
    let let_go = h
        .take_effects()
        .released(c)
        .expect("the active tab's watch");
    let closable =
        |h: &Harness| -> Vec<bool> { h.view().panes[0].tabs.iter().map(|t| t.closable).collect() };
    assert_eq!(closable(&h), [false, false]);
    h.key(Zone::List, CTRL, Vk::letter(b'W'), None);
    assert_eq!(drawn(&h, 0), ["A", "B"], "Ctrl+W is ignored meanwhile");
    h.reply(let_go, Reply::Released);
    assert_eq!(closable(&h), [true, true]);
}
