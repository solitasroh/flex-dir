//! Spec 01 §1: location identifier.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use flexdir_core::location::{ChildNameError, Location, ParseError};
use flexdir_core::text::{upper, Name, WStr};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn parse(s: &str) -> Result<Location, ParseError> {
    Location::parse(&w(s))
}

fn loc(s: &str) -> Location {
    parse(s).unwrap_or_else(|e| panic!("{s:?} should parse, got {e:?}"))
}

fn display(l: &Location) -> String {
    l.display().to_display()
}

fn hash_of(l: &Location) -> u64 {
    let mut h = DefaultHasher::new();
    l.hash(&mut h);
    h.finish()
}

/// §1.6 accepted, plus §1.2-§1.3 rows the spec derives from code. (input, Value, DisplayPath)
#[rustfmt::skip]
const ACCEPTED: &[(&str, &str, &str)] = &[
    (r"//server/share", r"\\?\UNC\server\share", r"\\server\share"),
    (r"C:\a", r"\\?\C:\a", r"C:\a"),
    (r"\\?\C:\Users", r"\\?\C:\Users", r"C:\Users"),
    (r"\\?\UNC\server\share", r"\\?\UNC\server\share", r"\\server\share"),
    (r"\\server", r"\\?\UNC\server", r"\\server"),
    (r"\\server\share\a\b", r"\\?\UNC\server\share\a\b", r"\\server\share\a\b"),
    (r"\\server\share\", r"\\?\UNC\server\share", r"\\server\share"),
    (r"\\server\share\a\..\b", r"\\?\UNC\server\share\b", r"\\server\share\b"),
    (r"\\server\share\.\a", r"\\?\UNC\server\share\a", r"\\server\share\a"),
    (r"\\server\\share", r"\\?\UNC\server\share", r"\\server\share"),
    (r"//server/share/a", r"\\?\UNC\server\share\a", r"\\server\share\a"),
    (r"\\wsl$\Ubuntu\home", r"\\?\UNC\wsl$\Ubuntu\home", r"\\wsl$\Ubuntu\home"),
    (r"\\server\share\..\..\..", r"\\?\UNC\server", r"\\server"),
    (r"\\10.10.10.23\공유", r"\\?\UNC\10.10.10.23\공유", r"\\10.10.10.23\공유"),
    (r"C:\a\.\b\..\c", r"\\?\C:\a\c", r"C:\a\c"),
    (r"C:\a\..\..\..", r"\\?\C:\", r"C:\"),
    (r"C:\Temp\", r"\\?\C:\Temp", r"C:\Temp"),
    (r"C:\", r"\\?\C:\", r"C:\"),
    (r"C:/a/b", r"\\?\C:\a\b", r"C:\a\b"),
    // §1.2: case kept as typed; only the whole input is trimmed, components are not.
    (r"c:\temp", r"\\?\c:\temp", r"c:\temp"),
    ("  C:\\a \t", r"\\?\C:\a", r"C:\a"),
    (r"C:\ a \b.", r"\\?\C:\ a \b.", r"C:\ a \b."),
    // §1.3: UNC checks characters after `..` is resolved.
    (r"\\srv\a|b\..\c", r"\\?\UNC\srv\c", r"\\srv\c"),
];

#[test]
fn s01_1_6_accepted_inputs() {
    for &(input, value, shown) in ACCEPTED {
        let l = loc(input);
        assert_eq!(display(&l), shown, "display of {input:?}");
        assert_eq!(
            l.folder_key().units(),
            upper(&w(value)).as_slice(),
            "value of {input:?}"
        );
        assert_eq!(
            l.is_network(),
            value.starts_with(r"\\?\UNC\"),
            "is_network of {input:?}"
        );
        assert_eq!(
            loc(shown),
            l,
            "display of {input:?} parses back to the same location"
        );
    }
}

/// §1.6 rejected, plus §1.3-§1.4 rows the spec derives from code. The `null` input has no
/// Rust counterpart.
#[rustfmt::skip]
const REJECTED: &[(&str, ParseError)] = &[
    (r"C:\a\b:stream", ParseError::AlternateDataStream),
    (r"\\server\sh|are", ParseError::InvalidCharacter),
    (r"docs", ParseError::RelativePath),
    (r"C:", ParseError::RelativePath),
    (r"C:docs", ParseError::RelativePath),
    (r"\docs", ParseError::RelativePath),
    ("", ParseError::Empty),
    ("   ", ParseError::Empty),
    (r"C:\a<b", ParseError::InvalidCharacter),
    (r"C:\a|b", ParseError::InvalidCharacter),
    (r"C:\a*b", ParseError::InvalidCharacter),
    (r"\\", ParseError::NetworkPathIncomplete),
    (r"\\\", ParseError::NetworkPathIncomplete),
    (r"//", ParseError::NetworkPathIncomplete),
    (r"\\?\UNC", ParseError::NetworkPathIncomplete),
    (r"\\?\UNC\", ParseError::NetworkPathIncomplete),
    // §1.3: local checks characters before `..` is resolved.
    (r"C:\a|b\..\c", ParseError::InvalidCharacter),
    // §1.4: the first problem character decides.
    (r"C:\a*b:c", ParseError::InvalidCharacter),
    (r"C:\a:b*c", ParseError::AlternateDataStream),
    ("C:\\a\u{1F}b", ParseError::InvalidCharacter),
];

#[test]
fn s01_1_6_rejected_inputs() {
    for &(input, reason) in REJECTED {
        assert_eq!(parse(input).err(), Some(reason), "{input:?}");
    }
}

const SAMPLES: &str = include_str!("data/casemap_samples.txt");

/// §1.3 step 2 trims what .NET `char.IsWhiteSpace` calls white space; the dump lists that set.
#[test]
fn s01_1_3_trims_dotnet_white_space() {
    let line = SAMPLES
        .lines()
        .find(|l| l.starts_with("W "))
        .expect("W line");
    let white: Vec<u16> = line[2..]
        .split(' ')
        .map(|h| u16::from_str_radix(h, 16).unwrap())
        .collect();
    for u in 0..=u16::MAX {
        let mut input = vec![u];
        input.extend(w(r"C:\a"));
        assert_eq!(
            Location::parse(&input).is_ok(),
            white.contains(&u),
            "leading U+{u:04X}"
        );
        let only = Location::parse(&[u]).err();
        assert_eq!(
            only == Some(ParseError::Empty),
            white.contains(&u),
            "only U+{u:04X}"
        );
    }
}

/// §1.7 (input, IsNetworkServer, Server, Name)
#[rustfmt::skip]
const DERIVED: &[(&str, bool, Option<&str>, &str)] = &[
    (r"\\server", true, Some(r"\\server"), r"\\server"),
    (r"\\10.10.10.23", true, Some(r"\\10.10.10.23"), r"\\10.10.10.23"),
    (r"\\10.10.10.23\home", false, Some(r"\\10.10.10.23"), r"home"),
    (r"\\server\share", false, Some(r"\\server"), r"share"),
    (r"\\server\share\a", false, Some(r"\\server"), r"a"),
    (r"\\server\share\a\b", false, Some(r"\\server"), r"b"),
    (r"C:\", false, None, r"C:\"),
    (r"C:\Temp", false, None, r"Temp"),
    (r"C:\Temp\a.txt", false, None, r"a.txt"),
    (r"C:\a\b", false, None, r"b"),
];

#[test]
fn s01_1_7_derived_properties() {
    for &(input, is_server, server, name) in DERIVED {
        let l = loc(input);
        assert_eq!(l.is_server(), is_server, "is_server of {input:?}");
        assert_eq!(
            l.server().as_ref().map(display).as_deref(),
            server,
            "server of {input:?}"
        );
        assert_eq!(l.name().to_display(), name, "name of {input:?}");
    }
}

/// §1.8 (location, parent)
#[rustfmt::skip]
const PARENTS: &[(&str, Option<&str>)] = &[
    (r"C:\", None),
    (r"C:\Temp", Some(r"\\?\C:\")),
    (r"C:\Temp\a\b", Some(r"\\?\C:\Temp\a")),
    (r"\\server\share\a\b", Some(r"\\server\share\a")),
    (r"\\server\share\a", Some(r"\\server\share")),
    (r"\\server\share", Some(r"\\server")),
    (r"\\server", None),
];

#[test]
fn s01_1_8_parent() {
    for &(input, parent) in PARENTS {
        let got = loc(input).parent();
        assert_eq!(got, parent.map(loc), "parent of {input:?}");
        if let (Some(got), Some(parent)) = (&got, parent) {
            assert_eq!(
                got.folder_key(),
                loc(parent).folder_key(),
                "parent value of {input:?}"
            );
        }
    }
}

/// §1.9 (parent, typed name, Value or reason). The `null` name has no Rust counterpart.
#[rustfmt::skip]
const CHILDREN: &[(&str, &str, Result<&str, ChildNameError>)] = &[
    (r"C:\Temp", "x", Ok(r"\\?\C:\Temp\x")),
    (r"C:\", "x", Ok(r"\\?\C:\x")),
    (r"\\server\share", "a", Ok(r"\\?\UNC\server\share\a")),
    (r"\\server", "share", Ok(r"\\?\UNC\server\share")),
    (r"C:\Temp", "b.txt", Ok(r"\\?\C:\Temp\b.txt")),
    (r"C:\Temp", "보고서 2026.xlsx", Ok(r"\\?\C:\Temp\보고서 2026.xlsx")),
    (r"C:\Temp", "a b", Ok(r"\\?\C:\Temp\a b")),
    // Names are not trimmed.
    (r"C:\Temp", " a ", Ok(r"\\?\C:\Temp\ a ")),
    (r"C:\Temp", "", Err(ChildNameError::Empty)),
    (r"C:\Temp", "   ", Err(ChildNameError::Empty)),
    (r"C:\Temp", r"a\b.txt", Err(ChildNameError::Separator)),
    (r"C:\Temp", "a/b.txt", Err(ChildNameError::Separator)),
    (r"C:\Temp", ".", Err(ChildNameError::RelativeElement)),
    (r"C:\Temp", "..", Err(ChildNameError::RelativeElement)),
    (r"C:\Temp", "회의록 10:30.txt", Err(ChildNameError::InvalidCharacter)),
    (r"C:\Temp", "무엇?.txt", Err(ChildNameError::InvalidCharacter)),
    (r"C:\Temp", "a|b.txt", Err(ChildNameError::InvalidCharacter)),
    (r"C:\Temp", "a:b", Err(ChildNameError::InvalidCharacter)),
    (r"C:\Temp", "a*b", Err(ChildNameError::InvalidCharacter)),
];

#[test]
fn s01_1_9_child_of_typed_name() {
    for &(parent, name, expected) in CHILDREN {
        let got = loc(parent).child(&w(name));
        match expected {
            Ok(value) => {
                let child = got.unwrap_or_else(|e| panic!("{parent:?} + {name:?}: {e:?}"));
                assert_eq!(
                    child.folder_key().units(),
                    upper(&w(value)).as_slice(),
                    "{parent:?} + {name:?}"
                );
                let shown = display(&child);
                assert!(
                    shown.ends_with(name),
                    "{parent:?} + {name:?} shows {shown:?}"
                );
            }
            Err(reason) => assert_eq!(got.err(), Some(reason), "{parent:?} + {name:?}"),
        }
    }
}

/// §1.9 `Combine`: a name from the file system that the rule rejects yields nothing.
#[test]
fn s01_1_9_child_of_listing() {
    let temp = loc(r"C:\Temp");
    for bad in ["a:b", "a*b"] {
        assert!(
            temp.child_of_listing(&Name::new(WStr::from(bad))).is_none(),
            "{bad:?}"
        );
    }
    let ok = temp
        .child_of_listing(&Name::new(WStr::from("b.txt")))
        .expect("b.txt");
    assert_eq!(display(&ok), r"C:\Temp\b.txt");
}

/// §1.10 (a, b, equal)
#[rustfmt::skip]
const EQUALITY: &[(&str, &str, bool)] = &[
    (r"\\?\C:\Temp", r"\\?\c:\temp", true),
    (r"\\Server\Share\A", r"\\server\share\a", true),
    (r"\\server\share", r"C:\server\share", false),
    (r"C:\a", r"C:\b", false),
];

#[test]
fn s01_1_10_equality() {
    for &(a, b, equal) in EQUALITY {
        assert_eq!(loc(a) == loc(b), equal, "{a:?} == {b:?}");
        if equal {
            assert_eq!(hash_of(&loc(a)), hash_of(&loc(b)), "hash {a:?} {b:?}");
        }
    }
}
