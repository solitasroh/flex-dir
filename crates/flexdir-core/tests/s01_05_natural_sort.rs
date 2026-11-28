//! Spec 01 §5: natural string order.
use std::cmp::Ordering::{Equal, Greater, Less};

use flexdir_core::sort::natural_cmp;
use flexdir_core::text::{Name, WStr};

fn name(s: &str) -> Name {
    Name::new(WStr::from(s))
}

/// (smaller, larger, the rule the row pins)
#[rustfmt::skip]
const PAIRS: &[(&str, &str, &str)] = &[
    ("file2", "file10", "digit runs by value"),
    ("a1b", "a10b", "a digit run in the middle too"),
    ("f99999999999999999999", "f100000000000000000000", "20+ digits, no overflow"),
    ("f12345678901234567890", "f12345678901234567891", "same length: digit by digit"),
    ("f99999999999999999999", "f0099999999999999999999", "same value: fewer leading zeros first"),
    ("img1", "img001", "fewer leading zeros first"),
    ("v0", "v00", "all-zero runs: shorter first"),
    ("img001b", "img1c", "later content beats the leading-zero difference"),
    ("apple", "Banana", "letter runs ignore case"),
    ("file1", "filea", "digits before letters"),
    ("file", "file2", "shorter prefix first"),
    ("atmp", "_tmp", "folds to upper case, not a locale order"),
    ("README", "readme", "case-only difference: ordinal, upper case first"),
    // Algorithm step 2, not pinned by a C# test: only ASCII digits make digit runs.
    ("file2", "file\u{FF11}", "fullwidth digits are letters"),
];

#[test]
fn s01_5_pairs_both_directions() {
    for &(small, large, rule) in PAIRS {
        assert_eq!(
            natural_cmp(&name(small), &name(large)),
            Less,
            "{small:?} < {large:?}: {rule}"
        );
        assert_eq!(
            natural_cmp(&name(large), &name(small)),
            Greater,
            "{large:?} > {small:?}: {rule}"
        );
    }
}

/// (input, sorted)
#[rustfmt::skip]
const SORTS: &[(&[&str], &[&str])] = &[
    (&["file10", "file1", "file20", "file3", "file2"], &["file1", "file2", "file3", "file10", "file20"]),
    (&["readme", "README", "ReadMe"], &["README", "ReadMe", "readme"]),
];

#[test]
fn s01_5_sorting() {
    for &(input, sorted) in SORTS {
        let mut names: Vec<Name> = input.iter().map(|s| name(s)).collect();
        names.sort_by(natural_cmp);
        let got: Vec<String> = names.iter().map(|n| n.raw().to_display()).collect();
        assert_eq!(got, sorted, "sorting {input:?}");
    }
}

#[test]
fn s01_5_equality() {
    assert_eq!(natural_cmp(&name("file10.txt"), &name("file10.txt")), Equal);
    assert_ne!(natural_cmp(&name("readme"), &name("README")), Equal);
}
