//! Spec 05 `## 마우스 동작` (4th `##` heading) over the list, 03 §11: the decision tables, then
//! the pointer state machine played as presses, moves and releases.
//!
//! The harness viewport is 800×9600 and Details rows are 24 high, so row `i` spans
//! y = 24i..24i+24 and the space under the last row is empty.
use flexdir_core::command::Command;
use flexdir_core::command::Mods;
use flexdir_core::effect::{Job, Slot, UiAction};
use flexdir_core::msg::{Button, Input, PointerEv, Target, TimerId};
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::text::{Name, WStr};
use flexdir_core::update::input::{
    click_kind, defers_selection, is_rename_gesture, marquee_selection, ClickKind,
};
use flexdir_core::viewmode::{Point, Viewport};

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
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
};
const CTRL_SHIFT: Mods = Mods {
    ctrl: true,
    shift: true,
    alt: false,
};

/// 수정키 판정표.
#[test]
fn s05_04_click_kind_by_modifiers() {
    #[rustfmt::skip]
    const CASES: &[(Mods, ClickKind)] = &[
        (NO, ClickKind::Select),
        (CTRL, ClickKind::Toggle),
        (SHIFT, ClickKind::Range),
        (CTRL_SHIFT, ClickKind::Range),
        (ALT, ClickKind::Select),
    ];
    for &(mods, kind) in CASES {
        assert_eq!(click_kind(mods), kind, "{mods:?}");
    }
}

/// 미루기 판정표.
#[test]
fn s05_04_which_clicks_wait_for_the_release() {
    #[rustfmt::skip]
    const CASES: &[(Mods, u32, bool, bool)] = &[
        (NO, 1, true, true),
        (NO, 1, false, false),
        (CTRL, 1, true, false),
        (SHIFT, 1, true, false),
        (NO, 2, true, false),
    ];
    for &(mods, clicks, selected, defers) in CASES {
        assert_eq!(
            defers_selection(mods, clicks, selected),
            defers,
            "{mods:?} clicks={clicks} selected={selected}"
        );
    }
}

/// 재클릭 이름 변경 판정표.
#[test]
fn s05_04_which_reclicks_rename() {
    #[rustfmt::skip]
    const CASES: &[(Mods, u32, bool, bool, bool)] = &[
        (NO, 1, true, true, true),
        (NO, 2, true, true, false),
        (CTRL, 1, true, true, false),
        (SHIFT, 1, true, true, false),
        (NO, 1, false, true, false),
        (NO, 1, true, false, false),
    ];
    for &(mods, clicks, sole, focus, renames) in CASES {
        assert_eq!(
            is_rename_gesture(mods, clicks, sole, focus),
            renames,
            "{mods:?} clicks={clicks} sole={sole} focus={focus}"
        );
    }
}

fn names(list: &[&str]) -> Vec<Name> {
    list.iter().map(|n| Name::new(WStr::from(*n))).collect()
}

/// (original selection, items hit, modifiers, new selection)
type MarqueeRow = (
    &'static [&'static str],
    &'static [&'static str],
    Mods,
    &'static [&'static str],
);

/// 선택 사각형 결합 규칙: Shift unites, Ctrl toggles, nothing takes the hits alone.
#[test]
fn s05_04_marquee_combines_with_the_original_selection() {
    #[rustfmt::skip]
    const CASES: &[MarqueeRow] = &[
        (&["a", "b"], &["b", "c"], SHIFT, &["a", "b", "c"]),
        (&["a", "b"], &["b", "c"], CTRL_SHIFT, &["a", "b", "c"]),
        (&["a", "b"], &["b", "c"], CTRL, &["a", "c"]),
        (&["a", "b"], &["b", "c"], NO, &["b", "c"]),
        (&["a"], &[], NO, &[]),
    ];
    for &(original, hits, mods, expected) in CASES {
        let mut got: Vec<String> = marquee_selection(&names(original), &names(hits), mods)
            .iter()
            .map(|n| n.raw().to_display())
            .collect();
        got.sort();
        assert_eq!(got, expected, "{original:?} {hits:?} {mods:?}");
    }
}

fn opened(entries: &[&str]) -> Harness {
    let mut h = Harness::new();
    h.open("C:\\w", entries.iter().map(|n| file(n, 1024)).collect());
    h.take_effects();
    h
}

fn down(h: &mut Harness, at: Point, mods: Mods) {
    h.pointer(PointerEv::Down {
        at,
        button: Button::Left,
        mods,
        list_had_focus: true,
    });
}

fn up(h: &mut Harness, at: Point, mods: Mods) {
    h.pointer(PointerEv::Up {
        at,
        button: Button::Left,
        mods,
        screen: (0, 0),
    });
}

fn drag_to(h: &mut Harness, at: Point, mods: Mods) {
    h.pointer(PointerEv::Move {
        at,
        left_down: true,
        mods,
    });
}

fn row(i: usize) -> Point {
    Point {
        x: 10.0,
        y: 24.0 * i as f32 + 12.0,
    }
}

/// 왼쪽 버튼 누름 7, 03 §11.1: plain, Ctrl and Shift clicks act at once and move the focus;
/// the range runs from the anchor, which a range click leaves where it was.
#[test]
fn s05_04_clicks_select_toggle_and_range() {
    let mut h = opened(&["a", "b", "c", "d", "e"]);
    h.click("b", NO);
    assert_eq!(h.selected(), ["b"]);
    assert_eq!(h.focused().as_deref(), Some("b"));
    h.click("d", CTRL);
    assert_eq!(h.selected(), ["b", "d"]);
    h.click("e", SHIFT);
    assert_eq!(h.selected(), ["d", "e"]);
    h.click("a", CTRL_SHIFT);
    assert_eq!(h.selected(), ["a", "b", "c", "d"]);
    assert_eq!(h.focused().as_deref(), Some("a"));
    h.click("c", ALT);
    assert_eq!(h.selected(), ["c"]);
    assert_eq!(h.status(), "5개 중 1개 선택 · 1 KB");
}

/// A plain press on a selected item changes nothing until the release, so a
/// multi-selection can be dragged; the release collapses it to that item.
#[test]
fn s05_04_a_press_on_the_selection_waits_for_the_release() {
    let mut h = opened(&["a", "b", "c"]);
    h.select(&["a", "b"]);
    down(&mut h, row(0), NO);
    assert_eq!(h.selected(), ["a", "b"]);
    up(&mut h, row(0), NO);
    assert_eq!(h.selected(), ["a"]);
}

/// 파일 드래그: past the drag distance a press on an item drags the whole selection, which
/// then stays; exactly the distance is not a drag.
#[test]
fn s05_04_dragging_carries_the_whole_selection() {
    let mut h = opened(&["a", "b", "c"]);
    h.select(&["a", "c"]);
    h.take_effects();
    let start = row(0);
    down(&mut h, start, NO);
    drag_to(
        &mut h,
        Point {
            x: start.x + 4.0,
            ..start
        },
        NO,
    );
    assert!(h.take_effects().ui().is_empty(), "exactly the threshold");
    drag_to(
        &mut h,
        Point {
            x: start.x + 4.5,
            ..start
        },
        NO,
    );
    let fx = h.take_effects();
    let dragged: Vec<String> = fx
        .ui()
        .iter()
        .find_map(|a| match a {
            UiAction::DragOut { paths } => {
                Some(paths.iter().map(|p| p.display().to_display()).collect())
            }
            _ => None,
        })
        .expect("a drag starts");
    assert_eq!(dragged, ["C:\\w\\a", "C:\\w\\c"]);
    drag_to(
        &mut h,
        Point {
            x: start.x + 40.0,
            ..start
        },
        NO,
    );
    assert!(h.take_effects().ui().is_empty(), "one drag at a time");
    up(&mut h, start, NO);
    assert_eq!(h.selected(), ["a", "c"], "the drag ate the deferred click");
}

/// Nothing selected or no folder: nothing to drag.
#[test]
fn s05_04_no_folder_no_drag() {
    let mut h = Harness::new();
    let start = row(0);
    down(&mut h, start, NO);
    drag_to(&mut h, Point { x: 100.0, ..start }, NO);
    assert!(h
        .take_effects()
        .ui()
        .iter()
        .all(|a| !matches!(a, UiAction::DragOut { .. })));
}

/// 더블클릭: the second press acts as a press, then opens; a folder in this tab, a file with
/// its program. With a modifier held nothing opens.
#[test]
fn s05_04_double_click_opens() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![dir("sub"), file("f.txt", 1)]);
    let tab = h.active_tab();
    h.take_effects();
    for _ in 0..2 {
        down(&mut h, row(0), NO);
        up(&mut h, row(0), NO);
    }
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\w\\sub"))
    );

    h.open("C:\\w", vec![dir("sub"), file("f.txt", 1)]);
    h.take_effects();
    h.advance_ms(1_000);
    for _ in 0..2 {
        down(&mut h, row(1), NO);
        up(&mut h, row(1), NO);
    }
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::FileOp), Job::Activate(l) if *l == loc("C:\\w\\f.txt")));

    h.advance_ms(1_000);
    for _ in 0..2 {
        down(&mut h, row(1), CTRL);
        up(&mut h, row(1), CTRL);
    }
    assert_eq!(
        h.take_effects().count(tab, Slot::FileOp),
        0,
        "Ctrl twice is two toggles"
    );
    assert_eq!(h.selected(), ["f.txt"]);
}

/// Two presses further apart than the double-click time, or the drag distance, are two
/// single clicks.
#[test]
fn s05_04_slow_or_distant_presses_are_single_clicks() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![dir("sub")]);
    let tab = h.active_tab();
    h.take_effects();
    down(&mut h, row(0), NO);
    up(&mut h, row(0), NO);
    h.advance_ms(500);
    down(&mut h, row(0), NO);
    up(&mut h, row(0), NO);
    assert_eq!(h.take_effects().count(tab, Slot::ViewState), 0);
    h.advance_ms(1_000);
    down(&mut h, row(0), NO);
    up(&mut h, row(0), NO);
    down(&mut h, Point { x: 20.0, ..row(0) }, NO);
    assert_eq!(h.take_effects().count(tab, Slot::ViewState), 0);
}

fn rename_timer(h: &mut Harness) -> Option<(TimerId, std::time::Duration)> {
    h.take_effects().timer()
}

/// 재클릭 이름 변경: a second single click on the only selected item renames it after the
/// double-click time; a press in between supersedes the wait.
#[test]
fn s05_04_a_reclick_renames_after_the_double_click_time() {
    let mut h = opened(&["a", "b"]);
    let tab = h.active_tab();
    h.click("a", NO);
    assert_eq!(rename_timer(&mut h), None, "the first click selects");
    h.click("a", NO);
    let (id, after) = rename_timer(&mut h).expect("the re-click waits");
    assert_eq!(after, std::time::Duration::from_millis(500));
    assert!(matches!(id, TimerId::RenameClick(t, _) if t == tab));
    h.fire(id);
    let fx = h.take_effects();
    assert!(fx
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusRenameEditor(t) if *t == tab)));
    assert_eq!(h.area().rename.map(|r| r.text).as_deref(), Some("a"));

    // A press during the wait (the second half of a double click) cancels it.
    let mut h = opened(&["a", "b"]);
    h.click("a", NO);
    h.click("a", NO);
    let (id, _) = rename_timer(&mut h).expect("waits");
    h.click("b", NO);
    h.fire(id);
    assert!(h.area().rename.is_none());
}

/// The re-click needs a list that already had focus: activating the other pane by a click
/// is not a rename.
#[test]
fn s05_04_a_reclick_into_an_unfocused_list_does_not_rename() {
    let mut h = opened(&["a"]);
    h.click("a", NO);
    h.take_effects();
    h.pointer(PointerEv::Down {
        at: row(0),
        button: Button::Left,
        mods: NO,
        list_had_focus: false,
    });
    up(&mut h, row(0), NO);
    let fx = h.take_effects();
    assert!(fx.timer().is_none());
    assert!(
        fx.ui().iter().any(|a| matches!(a, UiAction::FocusList(_))),
        "the list takes focus"
    );
}

fn right_click(h: &mut Harness, at: Point) {
    h.pointer(PointerEv::Up {
        at,
        button: Button::Right,
        mods: NO,
        screen: (640, 480),
    });
}

fn menu_names(h: &mut Harness) -> Option<Vec<String>> {
    let tab = h.active_tab();
    let fx = h.take_effects();
    fx.try_io(tab, Slot::ShellMenu)?;
    match fx.job(tab, Slot::ShellMenu) {
        Job::ShellMenu {
            names,
            screen,
            app_items,
            ..
        } => {
            assert_eq!(*screen, (640, 480));
            assert_eq!(app_items, &["즐겨찾기에 추가"]);
            Some(names.iter().map(|n| n.to_display()).collect())
        }
        _ => unreachable!(),
    }
}

/// 오른쪽 버튼 뗌, 03 §16: outside the selection the item is selected first; inside it the
/// whole selection is the target; empty space clears it and asks the folder's menu.
#[test]
fn s05_04_a_right_click_opens_the_shell_menu_on_release() {
    let mut h = opened(&["a", "b", "c"]);
    h.select(&["a", "b"]);
    h.take_effects();
    right_click(&mut h, row(1));
    assert_eq!(menu_names(&mut h), Some(vec!["a".into(), "b".into()]));
    assert_eq!(h.selected(), ["a", "b"]);

    right_click(&mut h, row(2));
    assert_eq!(menu_names(&mut h), Some(vec!["c".into()]));
    assert_eq!(h.selected(), ["c"]);

    right_click(&mut h, Point { x: 10.0, y: 500.0 });
    assert_eq!(menu_names(&mut h), Some(vec![]));
    assert!(h.selected().is_empty());

    // A press needs no folder; a menu does.
    let mut h = Harness::new();
    right_click(&mut h, row(0));
    assert_eq!(menu_names(&mut h), None);
}

/// `design/behavior-decisions.md` A-2 (05 uncertain 1): the scroll bars sit beside the
/// viewport and their presses are not item-area input. A point beyond the viewport changes
/// nothing: the selection stays and no marquee starts.
#[test]
fn s05_04_a_scroll_bar_press_leaves_the_list_alone() {
    let mut h = opened(&["a", "b", "c"]);
    h.select(&["a", "b"]);
    h.take_effects();
    let tab = h.active_tab();
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (400.0, 48.0),
            offset: (0.0, 0.0),
        },
    });
    let thumb = Point { x: 405.0, y: 10.0 };
    down(&mut h, thumb, NO);
    drag_to(&mut h, Point { x: 405.0, y: 40.0 }, NO);
    up(&mut h, Point { x: 405.0, y: 40.0 }, NO);
    right_click(&mut h, thumb);
    assert_eq!(h.selected(), ["a", "b"]);
    assert!(h.area().marquee.is_none());
    assert!(h.take_effects().is_empty());
}

/// 그룹 머리 줄: its click folds the group and is neither an item nor an empty-space click.
#[test]
fn s05_04_a_header_click_folds_and_keeps_the_selection() {
    let mut h = Harness::new();
    h.open(
        "C:\\w",
        vec![file("a.txt", 1), file("b.png", 1), file("c.txt", 1)],
    );
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    h.select(&["a.txt"]);
    // Headers PNG at row 0, TXT at row 2 (header rows are 28 high).
    h.toggle_group("TXT");
    assert_eq!(h.headers()[1], ("TXT".to_string(), 2, true));
    assert_eq!(
        h.selected(),
        Vec::<String>::new(),
        "a hidden row is not drawn"
    );
    h.toggle_group("TXT");
    assert_eq!(h.selected(), ["a.txt"], "the selection never changed");

    // A release away from the header is no click.
    let header = Point { x: 10.0, y: 5.0 };
    down(&mut h, header, NO);
    up(&mut h, Point { x: 10.0, y: 500.0 }, NO);
    assert!(!h.headers()[0].2);
}

fn empty() -> Point {
    Point { x: 10.0, y: 300.0 }
}

/// 선택 사각형: a press on empty space clears the selection at once; the rectangle shows only
/// past the drag distance and then selects the rows it touches.
#[test]
fn s05_04_the_marquee_starts_past_the_drag_distance() {
    let mut h = opened(&["a", "b", "c", "d", "e"]);
    h.select(&["a"]);
    down(&mut h, empty(), NO);
    assert!(h.selected().is_empty());
    drag_to(
        &mut h,
        Point {
            y: 296.0,
            ..empty()
        },
        NO,
    );
    assert!(h.area().marquee.is_none(), "exactly the threshold");
    drag_to(&mut h, Point { x: 30.0, y: 30.0 }, NO);
    assert_eq!(h.selected(), ["b", "c", "d", "e"]);
    let drawn = h.area().marquee.expect("drawn");
    assert_eq!(
        (drawn.x, drawn.y, drawn.w, drawn.h),
        (10.0, 30.0, 20.0, 270.0)
    );
    assert_eq!(
        h.focused().as_deref(),
        Some("a"),
        "the marquee does not move the focus"
    );
    up(&mut h, Point { x: 30.0, y: 30.0 }, NO);
    assert!(h.area().marquee.is_none());
    assert_eq!(h.selected(), ["b", "c", "d", "e"]);
}

/// The modifiers are read on every move; the original is the selection before the press.
#[test]
fn s05_04_the_marquee_reads_the_modifiers_on_each_move() {
    let mut h = opened(&["a", "b", "c", "d"]);
    h.select(&["a", "b"]);
    down(&mut h, empty(), NO);
    drag_to(&mut h, Point { x: 30.0, y: 30.0 }, SHIFT);
    assert_eq!(h.selected(), ["a", "b", "c", "d"]);
    drag_to(&mut h, Point { x: 30.0, y: 30.0 }, CTRL);
    assert_eq!(h.selected(), ["a", "c", "d"]);
    drag_to(&mut h, Point { x: 30.0, y: 60.0 }, NO);
    assert_eq!(h.selected(), ["c", "d"]);
}

/// A move with the button already up ends the session; the drawn rectangle goes.
#[test]
fn s05_04_a_move_without_the_button_cancels_the_marquee() {
    let mut h = opened(&["a", "b"]);
    down(&mut h, empty(), NO);
    drag_to(&mut h, Point { x: 30.0, y: 10.0 }, NO);
    assert!(h.area().marquee.is_some());
    h.pointer(PointerEv::Move {
        at: Point { x: 30.0, y: 40.0 },
        left_down: false,
        mods: NO,
    });
    assert!(h.area().marquee.is_none());
    drag_to(&mut h, Point { x: 30.0, y: 100.0 }, NO);
    assert_eq!(h.selected(), ["a", "b"], "nothing after the session ended");
}

/// The list losing the capture ends the marquee too.
#[test]
fn s05_04_losing_the_capture_ends_the_marquee() {
    let mut h = opened(&["a", "b"]);
    down(&mut h, empty(), NO);
    drag_to(&mut h, Point { x: 30.0, y: 10.0 }, NO);
    h.pointer(PointerEv::CaptureLost);
    assert!(h.area().marquee.is_none());
}

/// The marquee's draw rectangle is clipped to the list (spec 05 예: 200×200).
#[test]
fn s05_04_the_drawn_marquee_stays_inside_the_list() {
    let mut h = opened(&["a"]);
    let tab = h.active_tab();
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (200.0, 200.0),
            offset: (0.0, 0.0),
        },
    });
    down(&mut h, Point { x: 50.0, y: 60.0 }, NO);
    drag_to(&mut h, Point { x: 450.0, y: 460.0 }, NO);
    let drawn = h.area().marquee.expect("drawn");
    assert_eq!(
        (drawn.x, drawn.y, drawn.w, drawn.h),
        (50.0, 60.0, 150.0, 140.0)
    );
}

/// 마우스 보조 버튼: back and forward move the pane under the pointer, or the active one.
#[test]
fn s05_04_mouse_back_and_forward() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    h.open("C:\\b", vec![]);
    h.take_effects();
    let tab = h.active_tab();
    h.input(Input::NavButton {
        pane: None,
        forward: false,
    });
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\a")));
    h.serve(vec![]);
    h.input(Input::NavButton {
        pane: None,
        forward: true,
    });
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\b")));
}
