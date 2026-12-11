//! Spec 03 §9 played through keys: what a move does to the selection, Ctrl+Space, Enter,
//! Ctrl+A, collapsed groups, and the focus scrolled into view (spec 05 포커스 규칙).
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::{Job, Slot};
use flexdir_core::msg::{Input, Target};
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::viewmode::Viewport;

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: true,
    alt: false,
};

fn items(n: usize) -> Vec<std::sync::Arc<flexdir_core::item::Entry>> {
    (0..n).map(|i| file(&format!("a{i:02}"), 1)).collect()
}

fn opened(n: usize) -> Harness {
    let mut h = Harness::new();
    h.open("C:\\w", items(n));
    h
}

fn press(h: &mut Harness, mods: Mods, vk: Vk) {
    h.key(Zone::List, mods, vk, None);
}

/// §9.1 테스트가 고정한 예, the rows about the selection.
#[test]
fn s03_09_1_moves_and_the_selection() {
    let mut h = opened(8);
    press(&mut h, NO, Vk::DOWN);
    assert_eq!(
        (h.focused().as_deref(), h.selected()),
        (Some("a00"), vec!["a00".to_string()])
    );

    press(&mut h, SHIFT, Vk::DOWN);
    press(&mut h, SHIFT, Vk::DOWN);
    assert_eq!(h.focused().as_deref(), Some("a02"));
    assert_eq!(h.selected(), ["a00", "a01", "a02"]);
    // The anchor stayed at a00: back up shrinks the range.
    press(&mut h, SHIFT, Vk::UP);
    assert_eq!(h.selected(), ["a00", "a01"]);

    press(&mut h, NO, Vk::HOME);
    press(&mut h, CTRL, Vk::DOWN);
    assert_eq!(h.focused().as_deref(), Some("a01"));
    assert_eq!(h.selected(), ["a00"]);
    assert_eq!(h.status(), "8개 중 1개 선택 · 1 KB");
}

/// Shift+↓ in three tile columns selects the four items from a00 to a03.
#[test]
fn s03_09_1_a_range_in_tiles_runs_in_list_order() {
    let mut h = opened(8);
    let tab = h.active_tab();
    h.command(
        Command::ViewAs(flexdir_core::viewmode::ViewMode::Tiles),
        Target::Active,
    );
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (700.0, 400.0),
            offset: (0.0, 0.0),
        },
    });
    press(&mut h, NO, Vk::HOME);
    press(&mut h, SHIFT, Vk::DOWN);
    assert_eq!(h.focused().as_deref(), Some("a03"));
    assert_eq!(h.selected().len(), 4);
}

/// §9.1-1: arrow moves skip the rows of a collapsed group.
#[test]
fn s03_09_1_arrows_skip_collapsed_groups() {
    let mut h = Harness::new();
    h.open(
        "C:\\w",
        vec![file("a.md", 1), file("b.png", 1), file("c.txt", 1)],
    );
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    h.toggle_group("PNG");
    press(&mut h, NO, Vk::DOWN);
    press(&mut h, NO, Vk::DOWN);
    assert_eq!(h.focused().as_deref(), Some("c.txt"));
    press(&mut h, SHIFT, Vk::UP);
    assert_eq!(
        h.status(),
        "3개 중 2개 선택 · 1 KB",
        "the range leaves the hidden b.png out"
    );
}

/// An empty list: a move does nothing.
#[test]
fn s03_09_1_an_empty_list_does_nothing() {
    let mut h = opened(0);
    press(&mut h, NO, Vk::DOWN);
    assert_eq!(h.focused(), None);
}

/// §9.3 Ctrl+Space: toggles the focused item; without a focus nothing happens.
#[test]
fn s03_09_3_ctrl_space_toggles_the_focus() {
    let mut h = opened(3);
    press(&mut h, CTRL, Vk::SPACE);
    assert!(h.selected().is_empty());
    press(&mut h, NO, Vk::DOWN);
    press(&mut h, CTRL, Vk::DOWN);
    press(&mut h, CTRL, Vk::SPACE);
    assert_eq!(h.selected(), ["a00", "a01"]);
    press(&mut h, CTRL, Vk::SPACE);
    assert_eq!(h.selected(), ["a00"]);
}

/// §9.3 Enter: the focused item is opened, a folder in this tab.
#[test]
fn s03_09_3_enter_opens_the_focus() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![dir("sub"), file("f.txt", 1)]);
    let tab = h.active_tab();
    h.take_effects();
    press(&mut h, NO, Vk::RETURN);
    assert!(h.take_effects().is_empty(), "no focus, nothing to open");
    press(&mut h, NO, Vk::END);
    press(&mut h, NO, Vk::RETURN);
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::FileOp), Job::Activate(l) if *l == loc("C:\\w\\f.txt")));
    let run = fx.io(tab, Slot::FileOp);
    press(&mut h, NO, Vk::RETURN);
    assert!(
        h.take_effects().is_empty(),
        "not again while it runs (03 §2.8)"
    );
    h.reply(run, flexdir_core::effect::Reply::End(Ok(())));
    press(&mut h, NO, Vk::HOME);
    press(&mut h, NO, Vk::RETURN);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\w\\sub"))
    );
}

/// §9.3 Ctrl+A: every item, collapsed groups included; the focus stays.
#[test]
fn s03_09_3_ctrl_a_selects_the_whole_list() {
    let mut h = Harness::new();
    h.open(
        "C:\\w",
        vec![file("a.md", 1), file("b.png", 1), file("c.txt", 1)],
    );
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    h.toggle_group("PNG");
    h.focus("c.txt");
    press(&mut h, CTRL, Vk::letter(b'A'));
    assert_eq!(h.status(), "3개 중 3개 선택 · 1 KB");
    assert_eq!(h.focused().as_deref(), Some("c.txt"));
    // Ctrl+Shift+A is not select all.
    press(&mut h, NO, Vk::HOME);
    h.key(
        Zone::List,
        Mods {
            ctrl: true,
            shift: true,
            alt: false,
        },
        Vk::letter(b'A'),
        None,
    );
    assert_eq!(h.selected(), ["a.md"]);
}

/// 포커스 따라 스크롤: a move to a row off screen scrolls the least that shows it, and the
/// screen is told the new offset.
#[test]
fn s05_06_the_focus_is_scrolled_into_view() {
    let mut h = opened(25);
    let tab = h.active_tab();
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (400.0, 280.0),
            offset: (0.0, 0.0),
        },
    });
    press(&mut h, NO, Vk::END);
    assert_eq!(h.area().offset, (0.0, 25.0 * 28.0 - 280.0));
    press(&mut h, NO, Vk::HOME);
    assert_eq!(h.area().offset, (0.0, 0.0));
    press(&mut h, NO, Vk::NEXT);
    assert_eq!(h.focused().as_deref(), Some("a10"));
    assert_eq!(h.area().offset, (0.0, 11.0 * 28.0 - 280.0));
}
