//! Spec 04 §6.13 · §6.16 and spec 05 `## 탭 줄 배치와 스크롤` (9th `##` heading),
//! `### 휠`, `### 탭 끌기` (gap and target).
use flexdir_core::policy::tab_strip_wheel_notches;
use flexdir_core::tabstrip::{
    arrange, drop_index, gap_at, insertion_x, reveal, wheel, widths, Strip, MAX_TAB_WIDTH,
    MIN_TAB_WIDTH, PINNED_WIDTH, TAB_GAP, TAB_HEIGHT,
};

const P: bool = true;
const N: bool = false;

/// (pinned per tab in drawing order, strip width, tab widths)
#[rustfmt::skip]
const WIDTHS: &[(&[bool], f32, &[f32])] = &[
    (&[N, N], 1000.0, &[180.0, 180.0]),
    (&[N, N, N], 300.0, &[296.0 / 3.0, 296.0 / 3.0, 296.0 / 3.0]),
    (&[N, N, N], 200.0, &[90.0, 90.0, 90.0]),
    (&[P, N, N], 1000.0, &[28.0, 180.0, 180.0]),
    (&[P, P, P], 1000.0, &[28.0, 28.0, 28.0]),
    (&[P, P, P], 60.0, &[28.0, 28.0, 28.0]),
    (&[P, N, N], 300.0, &[28.0, 134.0, 134.0]),
    (&[], 300.0, &[]),
    (&[N, N], f32::INFINITY, &[180.0, 180.0]),
];

#[test]
fn s04_06_16_tab_widths() {
    assert_eq!(
        (PINNED_WIDTH, MIN_TAB_WIDTH, MAX_TAB_WIDTH),
        (28.0, 90.0, 180.0)
    );
    assert_eq!((TAB_GAP, TAB_HEIGHT), (2.0, 24.0));
    for &(pinned, available, expected) in WIDTHS {
        assert_eq!(
            widths(pinned, available),
            expected,
            "pinned {pinned:?}, width {available}"
        );
    }
}

#[test]
fn s04_06_16_strip_starts_and_extent() {
    let strip = Strip::new(vec![90.0, 28.0, 90.0]);
    assert_eq!(strip.starts, [0.0, 92.0, 122.0]);
    assert_eq!(strip.extent, 212.0);
    assert_eq!(Strip::new(Vec::new()).extent, 0.0);
}

/// (offset, tab start, tab width, strip width, new offset)
#[rustfmt::skip]
const REVEAL: &[(f32, f32, f32, f32, f32)] = &[
    (50.0, 60.0, 100.0, 300.0, 50.0),
    (100.0, 20.0, 90.0, 300.0, 20.0),
    (0.0, 400.0, 90.0, 300.0, 190.0),
    (0.0, 400.0, 500.0, 300.0, 400.0),
];

#[test]
fn s04_06_16_reveal_the_active_tab() {
    for &(offset, start, width, viewport, expected) in REVEAL {
        assert_eq!(
            reveal(offset, start, width, viewport),
            expected,
            "offset {offset}, start {start}, width {width}, viewport {viewport}"
        );
    }
}

/// Five 180 tabs: extent 908, so with a 300 strip the offset lives in [0, 608].
fn five() -> Strip {
    Strip::new(vec![180.0; 5])
}

/// (offset, strip width, tab to reveal because it just became active, new offset)
#[rustfmt::skip]
const ARRANGE: &[(f32, f32, Option<usize>, f32)] = &[
    (100.0, 300.0, None, 100.0),
    // derived from TabStripPanel.cs:195-203: clamp on every arrange, reveal only on change
    (1000.0, 300.0, None, 608.0),
    (-5.0, 300.0, None, 0.0),
    (100.0, 2000.0, None, 0.0),
    (500.0, 300.0, Some(0), 0.0),
    (0.0, 300.0, Some(4), 608.0),
    (0.0, 300.0, Some(1), 182.0 + 180.0 - 300.0),
    (100.0, 300.0, Some(1), 100.0),
];

#[test]
fn s04_06_16_arrange_reveals_then_clamps() {
    let strip = five();
    for &(offset, viewport, revealed, expected) in ARRANGE {
        assert_eq!(
            arrange(&strip, offset, viewport, revealed),
            expected,
            "offset {offset}, viewport {viewport}, reveal {revealed:?}"
        );
    }
}

/// (wheel delta, whole notches). The current integer division (behavior-decisions B-9).
#[rustfmt::skip]
const NOTCHES: &[(i32, i32)] = &[
    (120, 1),
    (240, 2),
    (-120, -1),
    (60, 0),
    (119, 0),
    (250, 2),
    (-60, 0),
    (-250, -2),
];

#[test]
fn s05_04_wheel_notches_policy() {
    for &(delta, expected) in NOTCHES {
        assert_eq!(tab_strip_wheel_notches(delta), expected, "delta {delta}");
    }
}

/// (offset, wheel delta, new offset) on `five()` in a 300 strip.
#[rustfmt::skip]
const WHEEL: &[(f32, i32, f32)] = &[
    (300.0, 120, 180.0),
    (300.0, -120, 420.0),
    (300.0, 60, 300.0),
    (300.0, 250, 60.0),
    (0.0, 120, 0.0),
    (600.0, -240, 608.0),
];

#[test]
fn s05_04_wheel_scrolls_the_strip_sideways() {
    let strip = five();
    for &(offset, delta, expected) in WHEEL {
        assert_eq!(
            wheel(&strip, offset, 300.0, delta),
            expected,
            "offset {offset}, delta {delta}"
        );
    }
}

/// Three 90 tabs with gap 2: [0,90] [92,182] [184,274].
fn three() -> Strip {
    Strip::new(vec![90.0; 3])
}

/// (pointer x, gap)
#[rustfmt::skip]
const GAP: &[(f32, usize)] = &[
    (10.0, 0),
    (100.0, 1),
    (160.0, 2),
    (400.0, 3),
    // derived: the centre itself is not past (TabDragInput.cs:123 strict `<`)
    (45.0, 0),
    (46.0, 1),
];

#[test]
fn s04_06_13_gap_under_the_pointer() {
    let strip = three();
    for &(x, expected) in GAP {
        assert_eq!(gap_at(&strip, 0.0, x), expected, "pointer {x}");
    }
    assert_eq!(gap_at(&Strip::new(Vec::new()), 0.0, 50.0), 0, "no tabs");
}

#[test]
fn s04_06_13_gap_uses_scrolled_positions() {
    // derived: tab rects are on-screen rects, so the offset shifts them left
    assert_eq!(gap_at(&three(), 92.0, 10.0), 1);
}

/// (gap, insertion line x)
#[rustfmt::skip]
const LINE: &[(usize, f32)] = &[
    (0, 0.0),
    (1, 91.0),
    (2, 183.0),
    (3, 274.0),
];

#[test]
fn s04_06_13_insertion_line() {
    let strip = three();
    for &(gap, expected) in LINE {
        assert_eq!(insertion_x(&strip, 0.0, gap), expected, "gap {gap}");
    }
    assert_eq!(insertion_x(&Strip::new(Vec::new()), 0.0, 0), 0.0, "no tabs");
}

/// (dragged tab's drawing position, gap, move target)
#[rustfmt::skip]
const TARGET: &[(usize, usize, usize)] = &[
    (0, 2, 1),
    (0, 3, 2),
    (2, 0, 0),
    (2, 1, 1),
    (1, 1, 1),
    (1, 2, 1),
];

#[test]
fn s04_06_13_drop_target() {
    for &(from, gap, expected) in TARGET {
        assert_eq!(drop_index(from, gap), expected, "from {from}, gap {gap}");
    }
}
