//! Spec 03 §10: type-ahead, played as characters typed into the list with gaps between them.
use flexdir_core::command::Command;
use flexdir_core::msg::Target;
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{file, Harness};

fn opened(entries: &[&str]) -> Harness {
    let mut h = Harness::new();
    h.open("C:\\w", entries.iter().map(|n| file(n, 1)).collect());
    h
}

const LIST: &[&str] = &["alpha", "banana", "beta", "bravo", "cherry"];

/// (list, (gap before in ms, character) …, focus after each character)
type Row = (
    &'static [&'static str],
    &'static [(u64, char)],
    &'static [&'static str],
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (LIST, &[(0, 'b')], &["banana"]),
    (LIST, &[(0, 'b'), (500, 'r')], &["banana", "bravo"]),
    (LIST, &[(0, 'b'), (500, 'a')], &["banana", "banana"]),
    (LIST, &[(0, 'b'), (1500, 'a')], &["banana", "alpha"]),
    (LIST, &[(0, 'b'), (1500, 'b'), (1500, 'b'), (1500, 'b')], &["banana", "beta", "bravo", "banana"]),
    (LIST, &[(0, 'b'), (200, 'b'), (200, 'b'), (200, 'b')], &["banana", "beta", "bravo", "banana"]),
    (LIST, &[(0, 'B')], &["banana"]),
    (LIST, &[(0, 'b'), (500, 'z')], &["banana", "banana"]),
    (&["alpha", "banana", "bb"], &[(0, 'b'), (200, 'b')], &["banana", "bb"]),
    (&["alpha", "banana", "beta"], &[(0, 'b'), (200, 'b'), (200, 'a')], &["banana", "beta", "banana"]),
    // derived: exactly one second is still the same search, a millisecond more is a new one
    (LIST, &[(0, 'b'), (1000, 'a')], &["banana", "banana"]),
    (LIST, &[(0, 'b'), (1001, 'a')], &["banana", "alpha"]),
    // derived: Hangul names and Hangul keys (spec 05 목록 "한글 포함")
    (&["가방", "나무", "나비", "다리"], &[(0, '나'), (300, '비')], &["나무", "나비"]),
    (&["가방", "나무", "나비", "다리"], &[(0, '나'), (300, '나')], &["나무", "나비"]),
];

#[test]
fn s03_10_type_ahead_examples() {
    for &(list, keys, expected) in CASES {
        let mut h = opened(list);
        let mut got = Vec::new();
        for &(gap, c) in keys {
            h.advance_ms(gap);
            h.type_text(&c.to_string());
            got.push(h.focused().unwrap_or_default());
        }
        assert_eq!(got, expected, "{list:?} {keys:?}");
        assert_eq!(
            h.selected(),
            [expected[expected.len() - 1]],
            "{list:?} {keys:?}"
        );
    }
}

/// An unmatched character moves nothing and keeps the selection.
#[test]
fn s03_10_no_match_moves_nothing() {
    let mut h = opened(LIST);
    h.type_text("c");
    h.advance_ms(500);
    h.type_text("z");
    assert_eq!(h.focused().as_deref(), Some("cherry"));
    assert_eq!(h.selected(), ["cherry"]);
    assert_eq!(h.status(), "5개 중 1개 선택 · 1 KB");
}

#[test]
fn s03_10_an_empty_list_ignores_typing() {
    let mut h = opened(&[]);
    h.take_effects();
    h.type_text("a");
    assert_eq!(h.focused(), None);
    assert!(h.take_effects().is_empty());
}

/// B-5 (03 uncertain 4): type-ahead searches the whole list, collapsed groups included, so
/// it can select a row that is not drawn.
#[test]
fn s03_10_type_ahead_reaches_into_collapsed_groups() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a.txt", 1), file("b.png", 1)]);
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    h.toggle_group("TXT");
    h.type_text("a");
    assert_eq!(h.selected(), Vec::<String>::new(), "a.txt is not drawn");
    assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB");
}
