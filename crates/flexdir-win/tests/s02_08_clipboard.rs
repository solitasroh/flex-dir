//! Spec 02 §8: Explorer-compatible clipboard bytes. Nothing here opens the real clipboard:
//! encoding, decoding, the read rules and the open retry are pure, and are tested in memory.
#![cfg(windows)]

use std::time::Duration;

use flexdir_core::location::Location;
use flexdir_win::clipboard::{
    effect_bytes, formats, hdrop_bytes, hdrop_strings, open_retrying, paste, preferred_drop_effect,
    Paste, CF_HDROP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn at(s: &str) -> Location {
    Location::parse(&wide(s)).unwrap()
}

fn le32(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(b[offset..offset + 4].try_into().unwrap())
}

#[rustfmt::skip]
const HEADER: &[(usize, &str, u32)] = &[
    (0, "pFiles", 20),
    (4, "pt.x", 0),
    (8, "pt.y", 0),
    (12, "fNC", 0),
    (16, "fWide", 1),
];

#[test]
fn s02_8_1_dropfiles_header() {
    let bytes = hdrop_bytes(&[at(r"C:\Temp\a.txt")]);
    for &(offset, field, value) in HEADER {
        assert_eq!(le32(&bytes, offset), value, "{field}");
    }
}

#[test]
fn s02_8_1_dropfiles_list_is_display_paths_double_nul_terminated() {
    let bytes = hdrop_bytes(&[at(r"C:\Temp\flex-dir\a.txt"), at(r"C:\Temp\flex-dir\b.txt")]);
    let mut list = wide(r"C:\Temp\flex-dir\a.txt");
    list.push(0);
    list.extend(wide(r"C:\Temp\flex-dir\b.txt"));
    list.extend([0, 0]);
    let expected: Vec<u8> = list.iter().flat_map(|u| u.to_le_bytes()).collect();
    assert_eq!(&bytes[20..], &expected[..]);
}

#[test]
fn s02_8_1_network_paths_have_no_extended_prefix() {
    let bytes = hdrop_bytes(&[at(r"\\10.10.10.23\공유\a.txt")]);
    assert_eq!(
        hdrop_strings(&bytes),
        vec![wide(r"\\10.10.10.23\공유\a.txt")]
    );
}

#[rustfmt::skip]
const EFFECTS: &[(bool, [u8; 4])] = &[
    (false, [1, 0, 0, 0]),
    (true, [2, 0, 0, 0]),
];

#[test]
fn s02_8_1_preferred_drop_effect_bytes() {
    for &(cut, bytes) in EFFECTS {
        assert_eq!(effect_bytes(cut), bytes, "cut {cut}");
    }
}

#[test]
fn s02_8_1_exactly_two_formats_and_none_for_no_items() {
    let paths = [at(r"C:\Temp\a.txt")];
    let blobs = formats(&paths, true);
    let ids: Vec<u32> = blobs.iter().map(|(f, _)| *f).collect();
    assert_eq!(ids, vec![CF_HDROP, preferred_drop_effect()]);
    assert_eq!(blobs[0].1, hdrop_bytes(&paths));
    assert_eq!(blobs[1].1, effect_bytes(true));
    // An empty list must not wipe what another app copied.
    assert!(formats(&[], false).is_empty());
}

#[test]
fn s02_8_the_registered_format_number_is_in_the_registered_range() {
    let id = preferred_drop_effect();
    assert!(id >= 0xC000, "{id:#x}");
    assert_eq!(preferred_drop_effect(), id);
}

fn hdrop_of(paths: &[&str]) -> Vec<u8> {
    let mut b = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    for p in paths {
        b.extend(wide(p).iter().chain(&[0]).flat_map(|u| u.to_le_bytes()));
    }
    b.extend([0, 0]);
    b
}

fn ansi(paths: &[&str]) -> Vec<u8> {
    let mut b = hdrop_of(paths);
    b[16] = 0;
    b
}

fn with_pfiles(p: u32) -> Vec<u8> {
    let mut b = hdrop_of(&[r"C:\Temp\a.txt"]);
    b[..4].copy_from_slice(&p.to_le_bytes());
    b
}

struct Read {
    name: &'static str,
    hdrop: Option<Vec<u8>>,
    effect: Option<Vec<u8>>,
    paths: Vec<&'static str>,
    cut: bool,
}

fn reads() -> Vec<Read> {
    let r = |name, hdrop, effect, paths, cut| Read {
        name,
        hdrop,
        effect,
        paths,
        cut,
    };
    vec![
        r("nothing", None, None, vec![], false),
        r(
            "CF_HDROP only",
            Some(hdrop_of(&[r"C:\Temp\a.txt"])),
            None,
            vec![r"C:\Temp\a.txt"],
            false,
        ),
        r(
            "effect 4 (link)",
            Some(hdrop_of(&[r"C:\Temp\a.txt"])),
            Some(vec![4, 0, 0, 0]),
            vec![r"C:\Temp\a.txt"],
            false,
        ),
        r(
            "effect 2|1",
            Some(hdrop_of(&[r"C:\Temp\a.txt"])),
            Some(vec![3, 0, 0, 0]),
            vec![r"C:\Temp\a.txt"],
            true,
        ),
        r(
            "one unparsable path",
            Some(hdrop_of(&[
                r"C:\Temp\a.txt:stream",
                r"C:\Temp\flex-dir\b.txt",
            ])),
            None,
            vec![r"C:\Temp\flex-dir\b.txt"],
            false,
        ),
        r(
            "only an unparsable path",
            Some(hdrop_of(&[r"C:\Temp\a.txt:stream"])),
            None,
            vec![],
            false,
        ),
        r(
            "a UNC path",
            Some(hdrop_of(&[r"\\10.10.10.23\공유\a.txt"])),
            None,
            vec![r"\\10.10.10.23\공유\a.txt"],
            false,
        ),
        r("bytes 1 2 3", Some(vec![1, 2, 3]), None, vec![], false),
        r(
            "fWide 0",
            Some(ansi(&[r"C:\Temp\a.txt"])),
            None,
            vec![],
            false,
        ),
        // Derived from code: an effect shorter than four bytes is copy.
        r(
            "short effect",
            Some(hdrop_of(&[r"C:\Temp\a.txt"])),
            Some(vec![2, 0]),
            vec![r"C:\Temp\a.txt"],
            false,
        ),
        // Derived from code: the list offset must lie inside the bytes and past the header.
        r(
            "pFiles below 20",
            Some(with_pfiles(19)),
            None,
            vec![],
            false,
        ),
        r(
            "pFiles at the end",
            Some(with_pfiles(hdrop_of(&[r"C:\Temp\a.txt"]).len() as u32)),
            None,
            vec![],
            false,
        ),
        // Derived from code: exactly the header is no list.
        r(
            "header only",
            Some(hdrop_of(&[])[..20].to_vec()),
            None,
            vec![],
            false,
        ),
        // Derived from code: no list means copy whatever the effect says.
        r(
            "effect without CF_HDROP",
            None,
            Some(vec![2, 0, 0, 0]),
            vec![],
            false,
        ),
    ]
}

#[test]
fn s02_8_2_read_rules() {
    for case in reads() {
        let got = paste(case.hdrop.as_deref(), case.effect.as_deref());
        let expected = Paste {
            paths: case.paths.iter().map(|p| at(p)).collect(),
            cut: case.cut,
        };
        assert_eq!(got, expected, "{}", case.name);
    }
}

type Strings = Vec<Vec<u16>>;

/// The raw list, before paths are parsed: `paste` would also drop garbage read from a wrong
/// offset, hiding a broken bound.
#[test]
fn s02_8_2_list_bounds() {
    let good = hdrop_of(&[r"C:\Temp\a.txt"]);
    #[rustfmt::skip]
    let cases: Vec<(&str, Vec<u8>, Strings)> = vec![
        ("well formed", good.clone(), vec![wide(r"C:\Temp\a.txt")]),
        ("pFiles below 20", with_pfiles(19), vec![]),
        ("pFiles at the end", with_pfiles(good.len() as u32), vec![]),
        ("header only", good[..20].to_vec(), vec![]),
        ("fWide 0", ansi(&[r"C:\Temp\a.txt"]), vec![]),
        // Derived from code: empty pieces between NULs are dropped.
        ("empty pieces", hdrop_of(&["", r"C:\a", ""]), vec![wide(r"C:\a")]),
    ];
    for (name, bytes, expected) in cases {
        assert_eq!(hdrop_strings(&bytes), expected, "{name}");
    }
}

#[rustfmt::skip]
const ROUND_TRIPS: &[(bool, &[&str])] = &[
    (false, &[r"C:\Temp\가나다.txt", r"D:\a b\c.bin"]),
    (true, &[r"C:\Temp\a.txt"]),
    (true, &[r"\\10.10.10.23\home\x"]),
];

#[test]
fn s02_8_2_copy_and_cut_round_trip() {
    for &(cut, paths) in ROUND_TRIPS {
        let paths: Vec<Location> = paths.iter().map(|p| at(p)).collect();
        let blobs = formats(&paths, cut);
        let back = paste(Some(&blobs[0].1), Some(&blobs[1].1));
        assert_eq!(back, Paste { paths, cut }, "cut {cut}");
    }
}

#[test]
fn s02_8_2_any_bytes_decode_without_panicking() {
    for len in 0..64usize {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + len) as u8).collect();
        let _ = paste(Some(&bytes), Some(&bytes));
    }
}

/// Failures before the clipboard opens, then: opened, attempts, sleeps.
#[rustfmt::skip]
const RETRY: &[(u32, bool, u32, u32)] = &[
    (0, true, 1, 0),
    (1, true, 2, 1),
    (4, true, 5, 4),
    // Five failures: give up after about 100 ms, quietly.
    (5, false, 5, 5),
    (u32::MAX, false, 5, 5),
];

#[test]
fn s02_8_1_open_is_tried_five_times_twenty_ms_apart() {
    for &(failures, opened, attempts, sleeps) in RETRY {
        let (mut tried, mut slept) = (0u32, Vec::new());
        let ok = open_retrying(
            &mut || {
                tried += 1;
                tried > failures
            },
            &mut |d| slept.push(d),
        );
        assert_eq!(ok, opened, "{failures}");
        assert_eq!(tried, attempts, "{failures}");
        assert_eq!(slept.len() as u32, sleeps, "{failures}");
        assert!(
            slept.iter().all(|&d| d == Duration::from_millis(20)),
            "{failures}"
        );
    }
}
