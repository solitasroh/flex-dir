//! Spec 03 §8: selection as a case-insensitive set of names plus an anchor.
use flexdir_core::selection::Selection;
use flexdir_core::text::{Name, WStr};

#[derive(Clone, Copy, Debug)]
enum Op {
    Single(&'static str),
    Toggle(&'static str),
    /// Range in the screen order `A B C D E`.
    Range(&'static str),
    RangeIn(&'static str, &'static [&'static str]),
    Clear,
    Retain(&'static [&'static str]),
    Replace(&'static [&'static str]),
}
use Op::{Clear, Range, RangeIn, Replace, Retain, Single, Toggle};

const SCREEN: &[&str] = &["A", "B", "C", "D", "E"];

fn name(s: &str) -> Name {
    Name::new(WStr::from(s))
}

fn names(list: &[&str]) -> Vec<Name> {
    list.iter().map(|s| name(s)).collect()
}

fn apply(sel: &mut Selection, op: Op) -> bool {
    match op {
        Single(n) => sel.select_single(&name(n)),
        Toggle(n) => sel.toggle(&name(n)),
        Range(n) => sel.select_range(&name(n), &names(SCREEN)),
        RangeIn(n, order) => sel.select_range(&name(n), &names(order)),
        Clear => sel.clear(),
        Retain(existing) => sel.retain(&names(existing)),
        Replace(list) => sel.replace(names(list)),
    }
}

/// (earlier ops, op under test, selected names as stored, anchor, op reported a change)
type Row = (
    &'static [Op],
    Op,
    &'static [&'static str],
    Option<&'static str>,
    bool,
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (&[], Single("a"), &["a"], Some("a"), true),
    (&[Single("a")], Single("a"), &["a"], Some("a"), false),
    (&[Single("a"), Toggle("b")], Single("a"), &["a"], Some("a"), true),
    // An equal name in other case is "already the only one", yet the new spelling is stored.
    (&[Single("a")], Single("A"), &["A"], Some("A"), false),
    (&[Single("a")], Toggle("b"), &["a", "b"], Some("b"), true),
    (&[Single("a"), Toggle("b")], Toggle("b"), &["a"], Some("b"), true),
    (&[Single("a")], Toggle("a"), &[], None, true),
    (&[Single("a")], Toggle("A"), &[], None, true),
    (&[Single("A")], Range("D"), &["A", "B", "C", "D"], Some("A"), true),
    (&[Single("D")], Range("B"), &["B", "C", "D"], Some("D"), true),
    (&[Single("C"), Range("E")], Range("A"), &["A", "B", "C"], Some("C"), true),
    (&[Single("A"), Toggle("E"), Single("B")], Range("C"), &["B", "C"], Some("B"), true),
    (&[], Range("C"), &["C"], Some("C"), true),
    (&[Single("A")], Range("gone.txt"), &["gone.txt"], Some("gone.txt"), true),
    (&[Single("a")], RangeIn("c", &["A", "B", "C", "D"]), &["A", "B", "C"], Some("a"), true),
    // Derived from code: an anchor missing from the order falls back like a missing target.
    (&[Single("zz")], Range("C"), &["C"], Some("C"), true),
    // Derived from code: a range always reports a change, even onto its own anchor.
    (&[Single("C")], Range("C"), &["C"], Some("C"), true),
    // Derived from code: the fallback reports a change by the single-select rule.
    (&[Single("zz")], Range("zz"), &["zz"], Some("zz"), false),
    (&[Single("a")], Clear, &[], None, true),
    (&[], Clear, &[], None, false),
    (&[Single("a"), Toggle("b")], Retain(&["a"]), &["a"], None, true),
    (&[Single("a"), Toggle("b")], Retain(&["A", "B", "c"]), &["a", "b"], Some("b"), false),
    (&[Single("a"), Toggle("b")], Retain(&[]), &[], None, true),
    (&[Single("a")], Replace(&["a"]), &["a"], Some("a"), false),
    (&[Single("a")], Replace(&["A"]), &["A"], Some("a"), false),
    (&[Single("a")], Replace(&["b", "c"]), &["b", "c"], None, true),
    (&[Single("a"), Toggle("b")], Replace(&["B", "c"]), &["B", "c"], Some("b"), true),
    (&[Single("a")], Replace(&["b", "B"]), &["b"], None, true),
];

fn stored(sel: &Selection) -> Vec<String> {
    let mut v: Vec<String> = sel.names().map(|n| n.raw().to_display()).collect();
    v.sort();
    v
}

#[test]
fn s03_8_selection() {
    for &(setup, op, expected, anchor, changed) in CASES {
        let mut sel = Selection::default();
        for &earlier in setup {
            apply(&mut sel, earlier);
        }
        let reported = apply(&mut sel, op);
        let mut expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
        expected.sort();
        assert_eq!(stored(&sel), expected, "{setup:?} then {op:?}");
        assert_eq!(sel.len(), expected.len(), "{setup:?} then {op:?} len");
        assert_eq!(
            sel.anchor().map(|n| n.raw().to_display()).as_deref(),
            anchor,
            "{setup:?} then {op:?} anchor"
        );
        assert_eq!(reported, changed, "{setup:?} then {op:?} changed");
    }
}

/// §16: what walks the selection itself (the shell menu, a drag out) gets the names in the
/// order the C# set gives them: as they were added, a name added after a removal taking the
/// place the last removed one left.
#[test]
fn s03_8_enumeration_order() {
    #[rustfmt::skip]
    const CASES: &[(&[Op], &[&str])] = &[
        (&[Single("C"), Toggle("A"), Toggle("B")],                           &["C", "A", "B"]),
        (&[Single("C"), Toggle("A"), Toggle("B"), Toggle("A"), Toggle("D")], &["C", "D", "B"]),
        // The place freed last is taken first.
        (&[Single("C"), Toggle("A"), Toggle("B"), Toggle("C"), Toggle("A"), Toggle("D"), Toggle("E")],
                                                                             &["E", "D", "B"]),
        (&[Single("E"), Range("B")],                                         &["B", "C", "D", "E"]),
        (&[Single("A"), Toggle("B"), Toggle("C"), Retain(&["A", "C"]), Toggle("D")],
                                                                             &["A", "D", "C"]),
        (&[Single("A"), Replace(&["D", "B", "d"])],                          &["D", "B"]),
        (&[Single("A"), Toggle("B"), Clear, Toggle("C"), Toggle("A")],       &["C", "A"]),
    ];
    for &(ops, expected) in CASES {
        let mut sel = Selection::default();
        for &op in ops {
            apply(&mut sel, op);
        }
        let walked: Vec<String> = sel.names().map(|n| n.raw().to_display()).collect();
        assert_eq!(walked, expected, "{ops:?}");
    }
}

#[test]
fn s03_8_membership_ignores_case() {
    let mut sel = Selection::default();
    sel.select_single(&name("Report.txt"));
    assert!(sel.contains(&name("REPORT.TXT")));
    assert!(!sel.contains(&name("other.txt")));
    assert!(!sel.is_empty());
}
