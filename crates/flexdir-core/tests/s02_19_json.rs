//! Spec 02 §19.2: the JSON System.Text.Json reads and writes. Expected values come from the
//! C# stores run by `tools/persist-probe` at tag v1.0.1 (System.Text.Json 10.0); see
//! fixtures/persist.
use flexdir_core::persist::json::{self, decode_text, parse, write, Number, Value};

const ESCAPES: &str = include_str!("fixtures/persist/golden/json/escapes.txt");
const DOUBLES: &str = include_str!("fixtures/persist/golden/json/doubles.txt");

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn written(v: &Value) -> String {
    String::from_utf8(write(v)).expect("writer emits ASCII")
}

/// Every UTF-16 unit inside a string, as `JsonSerializer.Serialize` writes it.
#[test]
fn s02_19_2_string_escapes_match_dotnet() {
    for line in ESCAPES.lines() {
        if let Some(token) = line.strip_prefix("pair ") {
            let s = written(&Value::String(w("\u{1F600}")));
            assert_eq!(&s[1..s.len() - 1], token, "surrogate pair");
            continue;
        }
        let (range, kind) = line.split_once(' ').expect("range and kind");
        let (lo, hi) = range.split_once('-').expect("range");
        let lo = u16::from_str_radix(lo, 16).expect("hex");
        let hi = u16::from_str_radix(hi, 16).expect("hex");
        for u in lo..=hi {
            let expected = match kind {
                "lit" => char::from(u as u8).to_string(),
                "u" => format!("\\u{u:04X}"),
                x => x.strip_prefix("x ").expect("lit, u or x").to_string(),
            };
            let s = written(&Value::String(vec![u]));
            assert_eq!(&s[1..s.len() - 1], expected, "unit {u:04X}");
        }
    }
}

/// .NET round-trip double text (`R`, which STJ also writes) for fixed and random values.
#[test]
fn s02_19_2_doubles_match_dotnet() {
    for line in DOUBLES.lines() {
        let mut cols = line.split('\t');
        let bits = u64::from_str_radix(cols.next().expect("bits"), 16).expect("hex bits");
        let (stj, r) = (cols.next().expect("json"), cols.next().expect("R"));
        let v = f64::from_bits(bits);
        assert_eq!(Number::from_f64(v).text(), stj, "{v:e} as STJ writes it");
        assert_eq!(stj, r, "{v:e}: STJ and R agree");
    }
}

#[test]
fn s02_19_2_indented_layout() {
    let v = json::object(vec![
        ("a", Value::Number(Number::from_i64(1))),
        ("b", Value::Null),
        (
            "c",
            Value::Array(vec![Value::Number(Number::from_i64(1)), Value::Bool(true)]),
        ),
        ("e", Value::Array(vec![])),
        ("o", json::object(vec![])),
        ("n", json::object(vec![("k", json::string("v"))])),
    ]);
    assert_eq!(
        written(&v),
        "{\r\n  \"a\": 1,\r\n  \"b\": null,\r\n  \"c\": [\r\n    1,\r\n    true\r\n  ],\r\n  \
         \"e\": [],\r\n  \"o\": {},\r\n  \"n\": {\r\n    \"k\": \"v\"\r\n  }\r\n}"
    );
}

/// (document, accepted). Outcomes measured through `JsonSettingsStore` (settings cases).
#[rustfmt::skip]
const GRAMMAR: &[(&str, bool)] = &[
    ("null", true),
    ("", false),
    ("  \r\n\t", false),
    ("[]", true),
    ("\"x\"", true),
    ("{} {}", false),
    ("{\"a\": 1} x", false),
    ("{\"a\": 1} \r\n ", true),
    ("{\"a\": 1,}", false),
    ("{\"a\": 1 // c\n}", false),
    ("{/* c */\"a\": 1}", false),
    ("{'a': 'b'}", false),
    ("{a: 1}", false),
    ("{\"a\" 1}", false),
    ("{\"a\": 1 \"b\": 2}", false),
    ("{\"a\": 1", false),
    ("12", true),
    ("-0", true),
    ("1.5", true),
    ("1e5", true),
    ("1E+2", true),
    ("2e-3", true),
    ("01", false),
    ("-", false),
    ("1.", false),
    (".5", false),
    ("+1", false),
    ("NaN", false),
    ("Infinity", false),
    ("1e400", true),
    ("1e", false),
    ("0x10", false),
    ("true", true),
    ("tru", false),
    ("True", false),
    ("Null", false),
    ("\"\\x\"", false),
    ("\"\\u12\"", false),
    ("\"a\tb\"", false),
    ("\"a\u{7F}b\"", true),
    ("\"\\uD800\"", true),
    ("\"\\/\\b\\f\\n\\r\\t\\\\\\\"\\u00e9\"", true),
];

#[test]
fn s02_19_2_reader_grammar() {
    for &(doc, accepted) in GRAMMAR {
        assert_eq!(parse(doc.as_bytes()).is_ok(), accepted, "{doc:?}");
    }
}

/// 64 nested containers are read, 65 fail (`doc-deep-63`, `doc-deep-64` with the root).
#[test]
fn s02_19_2_depth_limit() {
    let nested = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    assert!(parse(nested(64).as_bytes()).is_ok(), "64 deep");
    assert!(parse(nested(65).as_bytes()).is_err(), "65 deep");
}

#[test]
fn s02_19_2_escapes_decode_to_units() {
    let v = parse(br#""\/\b\f\n\r\t\\\"\u00e9\u00E9\uD83D\uDE00\uD800""#).expect("valid");
    assert_eq!(
        v,
        Value::String(vec![
            0x2F, 0x08, 0x0C, 0x0A, 0x0D, 0x09, 0x5C, 0x22, 0xE9, 0xE9, 0xD83D, 0xDE00, 0xD800
        ])
    );
}

/// The C# writer turns an unpaired surrogate into U+FFFD (`probe`: serialize lone D800).
#[test]
fn s02_19_2_unpaired_surrogate_written_as_replacement() {
    assert_eq!(
        written(&Value::String(vec![0x61, 0xD800, 0x62])),
        "\"a\\uFFFDb\""
    );
    assert_eq!(written(&Value::String(vec![0xDC00])), "\"\\uFFFD\"");
}

#[test]
fn s02_19_2_duplicate_members_kept_in_order() {
    let v = parse(br#"{"a": 1, "a": 2}"#).expect("valid");
    let Value::Object(members) = v else {
        panic!("object expected")
    };
    let texts: Vec<&str> = members
        .iter()
        .map(|(_, v)| match v {
            Value::Number(n) => n.text(),
            _ => panic!("number expected"),
        })
        .collect();
    assert_eq!(texts, ["1", "2"]);
}

/// (bytes, text) as `File.ReadAllText` decodes them (`enc-*` settings cases).
#[rustfmt::skip]
const TEXT: &[(&[u8], &str)] = &[
    (b"\xEF\xBB\xBF{}", "{}"),
    (b"\xFF\xFE{\x00}\x00", "{}"),
    (b"\xFE\xFF\x00{\x00}", "{}"),
    (b"\xFF\xFE\x00\x00{\x00\x00\x00}\x00\x00\x00", "{}"),
    (b"\x00\x00\xFE\xFF\x00\x00\x00{\x00\x00\x00}", "{}"),
    (b"{}", "{}"),
    (b"\xEF\xBB\xBF\xEF\xBB\xBF{}", "\u{FEFF}{}"),
    // `enc-utf16le-lone`, `-reversed`, `-odd`: unpaired units and a dangling byte.
    (b"\xFF\xFEa\x00\x00\xD8b\x00", "a\u{FFFD}b"),
    (b"\xFF\xFE\x00\xDC\x00\xD8", "\u{FFFD}\u{FFFD}"),
    (b"\xFF\xFE{\x00}\x00 ", "{}\u{FFFD}"),
    (b"a\xC3\x28b\xFFc\xE2\x82", "a\u{FFFD}(b\u{FFFD}c\u{FFFD}"),
    (b"a\xC0\xAFb\xED\xA0\x80c\xF4\x90\x80\x80d",
        "a\u{FFFD}\u{FFFD}b\u{FFFD}\u{FFFD}\u{FFFD}c\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}d"),
];

#[test]
fn s02_19_2_text_decoding() {
    for &(bytes, text) in TEXT {
        assert_eq!(decode_text(bytes), w(text), "{bytes:02X?}");
    }
}

/// (number text, STJ GetInt32). `g-count-*` view-state cases: `2.0`, `1e1` and overflow fail.
#[rustfmt::skip]
const INTS: &[(&str, Option<i32>)] = &[
    ("2", Some(2)),
    ("-0", Some(0)),
    ("2147483647", Some(i32::MAX)),
    ("-2147483648", Some(i32::MIN)),
    ("2147483648", None),
    ("-2147483649", None),
    ("2.0", None),
    ("1e1", None),
    ("1.5", None),
];

#[test]
fn s02_19_2_integer_reads() {
    for &(text, expected) in INTS {
        let Ok(Value::Number(n)) = parse(text.as_bytes()) else {
            panic!("{text} is a number")
        };
        assert_eq!(n.as_i32(), expected, "{text}");
    }
    let Ok(Value::Number(huge)) = parse(b"1e400") else {
        panic!("1e400 is a number")
    };
    assert_eq!(
        huge.as_f64(),
        f64::INFINITY,
        "out of range reads as infinity"
    );
}
