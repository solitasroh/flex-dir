//! Spec 02 §19.4 `favorites.json`. Expectations come from `JsonFavoriteStore` itself
//! (`tools/persist-probe` at tag v1.0.1, System.Text.Json 10.0): `fixtures/persist/favorites`; `cs-*` cases
//! are the inputs of `JsonFavoriteStoreTests`.
//!
//! Not applicable here: "save copies the list" (the codec takes a slice and returns bytes),
//! "no view-state.json is created", the `.tmp` replace, a locked file, a cancelled token.
use std::fs;
use std::path::Path;

use flexdir_core::location::Location;
use flexdir_core::persist::{decode_favorites, encode_favorites, Decoded};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/persist");

fn esc(units: &[u16]) -> String {
    let mut out = String::from("\"");
    for &u in units {
        if (0x20..0x7F).contains(&u) && u != 0x22 && u != 0x5C {
            out.push(char::from(u as u8));
        } else {
            out.push_str(&format!("\\u{u:04X}"));
        }
    }
    out.push('"');
    out
}

fn dump(d: &Decoded<Vec<(Location, String)>>) -> String {
    let (list, bak) = match d {
        Decoded::Ok(list) => (list.as_slice(), false),
        Decoded::Corrupt => (&[][..], true),
    };
    let items: Vec<String> = list
        .iter()
        .map(|(l, label)| {
            let label: Vec<u16> = label.encode_utf16().collect();
            format!("{}|{}", esc(l.display().units()), esc(&label))
        })
        .collect();
    format!(
        "count={} items=[{}] bak={}",
        list.len(),
        items.join(","),
        bak
    )
}

fn at(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).expect("valid path")
}

fn read(json: &str) -> Vec<(String, String)> {
    match decode_favorites(json.as_bytes()) {
        Decoded::Ok(list) => list
            .into_iter()
            .map(|(l, label)| (l.display().to_display(), label))
            .collect(),
        Decoded::Corrupt => panic!("{json} read as corrupt"),
    }
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|&(p, l)| (p.to_string(), l.to_string()))
        .collect()
}

/// §19.4 읽기 (file, favorites as (display path, label))
#[rustfmt::skip]
const READS: &[(&str, &[(&str, &str)])] = &[
    (r#"{"favorites": [{"path": "??", "label": "깨진 것"}, {"path": "C:\\work", "label": "작업"}]}"#, &[(r"C:\work", "작업")]),
    (r#"{"favorites": [{"path": "C:\\work"}]}"#, &[(r"C:\work", "work")]),
    (r#"{"favorites": [{"path": "C:\\work", "label": "  "}]}"#, &[(r"C:\work", "work")]),
    (r#"{"favorites": []}"#, &[]),
    (r#"{}"#, &[]),
];

#[test]
fn s02_19_4_read() {
    for &(json, expected) in READS {
        assert_eq!(read(json), pairs(expected), "{json}");
    }
}

/// §19.4 예시: both orders and the escaped Korean label, byte for byte.
#[test]
fn s02_19_4_example() {
    let example = "{\r\n  \"favorites\": [\r\n    {\r\n      \"path\": \"C:\\\\work\",\r\n      \
        \"label\": \"\\uC791\\uC5C5\"\r\n    },\r\n    {\r\n      \
        \"path\": \"\\\\\\\\10.10.10.23\\\\home\",\r\n      \"label\": \"NAS\"\r\n    }\r\n  ]\r\n}";
    let list = vec![
        (at(r"C:\work"), "작업".to_string()),
        (at(r"\\10.10.10.23\home"), "NAS".to_string()),
    ];
    assert_eq!(String::from_utf8(encode_favorites(&list)).unwrap(), example);
    assert_eq!(
        read(example),
        pairs(&[(r"C:\work", "작업"), (r"\\10.10.10.23\home", "NAS")])
    );
}

#[test]
fn s02_19_4_corrupt() {
    assert_eq!(decode_favorites(b"{ \"favorites\": ["), Decoded::Corrupt);
}

/// `null` in the list: the C# store throws `NullReferenceException` out of `LoadAsync`;
/// Rust skips the entry like an unreadable path.
#[rustfmt::skip]
const DEVIATIONS: &[(&str, &str)] = &[
    ("element-null.json", r#"count=1 items=["C:\u005Ca"|"a"] bak=false"#),
];

#[test]
fn s02_19_4_matches_csharp_store() {
    let dir = Path::new(FIXTURES).join("favorites");
    let expected = fs::read_to_string(dir.join("expected.tsv")).unwrap();
    let mut seen = 0;
    for line in expected.lines() {
        let (name, csharp) = line.split_once('\t').unwrap();
        let bytes = fs::read(dir.join("cases").join(name)).unwrap();
        let want = DEVIATIONS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(csharp, |(_, rust)| rust);
        assert_eq!(dump(&decode_favorites(&bytes)), want, "{name}");
        seen += 1;
    }
    assert_eq!(seen, fs::read_dir(dir.join("cases")).unwrap().count());
}

#[test]
fn s02_19_4_matches_csharp_output() {
    let dir = Path::new(FIXTURES).join("golden");
    let log = fs::read_to_string(dir.join("golden.log")).unwrap();
    let mut seen = 0;
    for entry in fs::read_dir(dir.join("favorites")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let bytes = fs::read(&path).unwrap();
        let decoded = decode_favorites(&bytes);
        let saved = log
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .find(|(n, d)| *n == name && d.starts_with("count="))
            .map(|(_, d)| d)
            .unwrap();
        assert_eq!(dump(&decoded), format!("{saved} bak=false"), "{name}");
        let Decoded::Ok(list) = decoded else {
            panic!("{name} read as corrupt")
        };
        assert_eq!(encode_favorites(&list), bytes, "{name} written back");
        seen += 1;
    }
    assert_eq!(seen, 3, "golden favorites files");
}

/// A file Rust wrote (`rust-written/rust.json`, an unpaired surrogate in a path) as the C#
/// store reads it after a rollback.
#[test]
fn s02_19_4_csharp_reads_rust_output() {
    let dir = Path::new(FIXTURES).join("favorites");
    let bytes = fs::read(dir.join("rust-written/rust.json")).unwrap();
    let decoded = decode_favorites(&bytes);
    let Decoded::Ok(list) = &decoded else {
        panic!("Rust output read as corrupt")
    };
    assert_eq!(
        encode_favorites(list),
        bytes,
        "the file is what Rust writes"
    );
    let csharp = fs::read_to_string(dir.join("rust-written.tsv")).unwrap();
    assert_eq!(format!("rust.json\t{}", dump(&decoded)), csharp.trim_end());
}
