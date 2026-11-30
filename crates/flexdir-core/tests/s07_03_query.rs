//! Spec 07 §3: how the typed text becomes a name test.
use flexdir_core::search::{Query, QueryError};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn words(text: &str) -> Query {
    Query::parse(text, false).expect("valid query")
}

fn regex(text: &str) -> Query {
    Query::parse(text, true).expect("valid regex")
}

/// (query, names that match, names that do not) — the table in spec 07 §3.1.
#[rustfmt::skip]
const TABLE: &[(&str, &[&str], &[&str])] = &[
    ("toml", &["Cargo.toml", "TOML-notes.md"], &["tom.l"]),
    ("cargo toml", &["Cargo.toml", "toml-cargo.txt"], &["Cargo.lock"]),
    ("*.rs", &["main.rs", ".rs"], &["main.rs.bak"]),
    ("test*", &["test_a.rs", "Tests"], &["my_test.rs"]),
    ("a?c", &["abc", "A-C"], &["ac", "abbc"]),
    ("*.rs update", &["update.rs", "my_update_x.rs"], &["update.toml"]),
];

#[test]
fn spec_table() {
    for &(query, hits, misses) in TABLE {
        let q = words(query);
        for name in hits {
            assert!(q.matches(&w(name)), "{query:?} should match {name:?}");
        }
        for name in misses {
            assert!(!q.matches(&w(name)), "{query:?} should not match {name:?}");
        }
    }
}

#[test]
fn question_mark_is_one_scalar() {
    let q = words("?.txt");
    assert!(q.matches(&w("가.txt")));
    assert!(q.matches(&w("😀.txt")), "a surrogate pair is one character");
    assert!(!q.matches(&w("가나.txt")));
}

#[test]
fn case_folds_like_ordinal_ignore_case() {
    assert!(words("ÄRGER").matches(&w("ärger.txt")));
    assert!(words("readme").matches(&w("README.md")));
}

#[test]
fn tabs_and_repeated_spaces_split_words() {
    let q = words("  cargo\t\ttoml  ");
    assert!(q.matches(&w("Cargo.toml")));
    assert!(!q.matches(&w("Cargo.lock")));
}

#[test]
fn star_alone_matches_everything() {
    assert!(words("*").matches(&w("anything")));
    assert!(words("*").matches(&w("")));
}

#[test]
fn unpaired_surrogate_names_still_compare() {
    let mut name = w("bad");
    name.push(0xD800);
    name.extend(w(".txt"));
    assert!(words("bad").matches(&name));
    assert!(words("*.txt").matches(&name));
    assert!(words("bad?.txt").matches(&name));
}

#[test]
fn empty_text_is_not_a_query() {
    for text in ["", "   ", "\t \t"] {
        assert!(matches!(Query::parse(text, false), Err(QueryError::Empty)));
        assert!(matches!(Query::parse(text, true), Err(QueryError::Empty)));
    }
}

#[test]
fn regex_mode_finds_anywhere_and_ignores_case() {
    let q = regex(r"\d{3}\.LOG");
    assert!(q.matches(&w("app-123.log")));
    assert!(!q.matches(&w("app-12.log")));
}

#[test]
fn regex_mode_keeps_spaces() {
    let q = regex("my file");
    assert!(q.matches(&w("My File.txt")));
    assert!(!q.matches(&w("my-file.txt")));
}

#[test]
fn regex_anchors_and_case_switch() {
    assert!(!regex("^rs$").matches(&w("main.rs")));
    assert!(regex("^main").matches(&w("MAIN.rs")));
    assert!(!regex("(?-i)^main").matches(&w("MAIN.rs")));
}

#[test]
fn wildcards_are_literal_in_regex_mode() {
    // `*.rs` is not a valid regex: a repetition with nothing before it.
    assert!(matches!(
        Query::parse("*.rs", true),
        Err(QueryError::Regex(_))
    ));
}

#[test]
fn bad_regex_reports_the_cause() {
    match Query::parse("(abc", true) {
        Err(QueryError::Regex(cause)) => assert_eq!(cause, "unclosed group"),
        other => panic!("expected a regex error, got {other:?}"),
    }
}

#[test]
fn query_is_shared_across_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Query>();
}

#[test]
fn s07_5_5_narrower_texts_are_the_spec_examples() {
    for (was, now) in [
        ("report", "report 2025"),
        ("rep", "report"),
        ("*.rs main", "*.rs main2"),
        ("Rep", "REPORT"),
        ("a b", "ab"),
    ] {
        assert!(words(now).narrows(&words(was)), "{was} -> {now}");
    }
    for (was, now) in [("report", "rep"), ("*.rs", "*.r?"), ("ab", "a b")] {
        assert!(!words(now).narrows(&words(was)), "{was} -> {now}");
    }
    assert!(!regex("report").narrows(&words("rep")));
}
