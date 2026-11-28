//! Spec 01 §0.1: the two string comparisons, and the .NET case tables behind them.
use std::cmp::Ordering::{self, Equal, Greater, Less};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use flexdir_core::text::{cmp_ignore_case, cmp_ordinal, lower, upper, Name, WStr};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn hash_of(n: &Name) -> u64 {
    let mut h = DefaultHasher::new();
    n.hash(&mut h);
    h.finish()
}

/// (a, b, cmp_ignore_case(a, b), cmp_ordinal(a, b))
#[rustfmt::skip]
const CASES: &[(&str, &str, Ordering, Ordering)] = &[
    // Folds to upper case: `a` becomes 0x41 and sorts before `_` (0x5F).
    ("atmp", "_tmp", Less, Greater),
    ("abc", "ABC", Equal, Greater),
    ("README", "readme", Equal, Less),
    // Common prefix: the shorter one first.
    ("file", "file2", Less, Less),
    ("FILE", "file2", Less, Less),
    // Simple 1:1 mapping only: no `ß` -> `SS`.
    ("straße", "STRASSE", Greater, Greater),
    ("", "", Equal, Equal),
    ("", "a", Less, Less),
];

#[test]
fn s01_0_1_ignore_case_and_ordinal() {
    for &(a, b, ignore_case, ordinal) in CASES {
        assert_eq!(
            cmp_ignore_case(&w(a), &w(b)),
            ignore_case,
            "ignore case {a:?} vs {b:?}"
        );
        assert_eq!(
            cmp_ignore_case(&w(b), &w(a)),
            ignore_case.reverse(),
            "ignore case {b:?} vs {a:?}"
        );
        assert_eq!(cmp_ordinal(&w(a), &w(b)), ordinal, "ordinal {a:?} vs {b:?}");
    }
}

#[test]
fn s01_0_1_name_equality_and_hash_ignore_case() {
    let a = Name::new(WStr::from("Read.ME"));
    let b = Name::new(WStr::from("read.me"));
    assert_eq!(a, b);
    assert_eq!(hash_of(&a), hash_of(&b));
    assert_eq!(
        a.raw().units(),
        w("Read.ME").as_slice(),
        "raw spelling kept"
    );
    assert_ne!(Name::new(WStr::from("a")), Name::new(WStr::from("b")));
}

#[test]
fn s01_0_1_unpaired_surrogates_survive() {
    let units = [0x0061, 0xD800, 0x0062, 0xDC00];
    let s = WStr::from_units(&units);
    assert_eq!(s.units(), &units);
    assert_eq!(upper(&units), vec![0x0041, 0xD800, 0x0042, 0xDC00]);
    assert_eq!(lower(&[0x0041, 0xDFFF]), vec![0x0061, 0xDFFF]);
}

fn units(field: &str) -> Vec<u16> {
    field
        .split('.')
        .map(|h| u16::from_str_radix(h, 16).unwrap())
        .collect()
}

const SAMPLES: &str = include_str!("data/casemap_samples.txt");

#[test]
fn s01_0_1_upper_and_lower_match_dotnet_samples() {
    let mut checked = 0;
    for line in SAMPLES.lines().filter(|l| l.starts_with("M ")) {
        let f: Vec<&str> = line.split(' ').collect();
        let input = units(f[1]);
        assert_eq!(upper(&input), units(f[2]), "ToUpperInvariant {line}");
        assert_eq!(lower(&input), units(f[3]), "ToLowerInvariant {line}");
        checked += 1;
    }
    assert!(checked > 10_000, "sample list present ({checked})");
}

#[test]
fn s01_0_1_ignore_case_matches_dotnet_samples() {
    let mut checked = 0;
    for line in SAMPLES.lines().filter(|l| l.starts_with("C ")) {
        let f: Vec<&str> = line.split(' ').collect();
        let (a, b) = (units(f[1]), units(f[2]));
        let expected = match f[3] {
            "-1" => Less,
            "0" => Equal,
            "1" => Greater,
            other => panic!("bad sign {other}"),
        };
        assert_eq!(
            cmp_ignore_case(&a, &b),
            expected,
            "OrdinalIgnoreCase {line}"
        );
        let (na, nb) = (
            Name::new(WStr::from_units(&a)),
            Name::new(WStr::from_units(&b)),
        );
        assert_eq!(na == nb, expected == Equal, "Name equality {line}");
        if expected == Equal {
            assert_eq!(hash_of(&na), hash_of(&nb), "Name hash {line}");
        }
        checked += 1;
    }
    assert!(checked > 6_000, "sample list present ({checked})");
}
