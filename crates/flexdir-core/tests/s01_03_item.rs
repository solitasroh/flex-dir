//! Spec 01 §3: listing entry, extension rule, Win32 attributes to flags.
use std::sync::Arc;

use flexdir_core::item::{name_without_extension, Entry, Flags, RowTexts};
use flexdir_core::text::WStr;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn texts() -> RowTexts {
    let empty: Arc<str> = Arc::from("");
    RowTexts {
        size: empty.clone(),
        modified: empty.clone(),
        type_name: empty,
    }
}

fn entry(name: &str, flags: Flags) -> Entry {
    Entry::new(WStr::from(name), 0, None, flags, texts())
}

/// §3.1 (name, directory, Extension, NameWithoutExtension)
#[rustfmt::skip]
const EXTENSIONS: &[(&str, bool, &str, &str)] = &[
    (".bashrc", false, "", ".bashrc"),
    ("report.tar.gz", false, "gz", "report.tar"),
    ("README", false, "", "README"),
    ("PHOTO.JPG", false, "jpg", "PHOTO"),
    ("My.Folder", true, "", "My.Folder"),
    // Spec 01 uncertain 9, derived from code: a trailing dot leaves no extension and drops the dot.
    ("file.", false, "", "file"),
];

#[test]
fn s01_3_1_extension() {
    for &(name, dir, ext, stem) in EXTENSIONS {
        let flags = if dir {
            Flags::DIRECTORY
        } else {
            Flags::default()
        };
        let e = entry(name, flags);
        assert_eq!(e.ext.raw().to_display(), ext, "extension of {name:?}");
        assert_eq!(e.name.raw().to_display(), name, "name of {name:?} kept");
        assert_eq!(e.is_dir(), dir, "is_dir of {name:?}");
        assert_eq!(
            name_without_extension(&w(name), dir),
            w(stem).as_slice(),
            "stem of {name:?}"
        );
    }
}

/// §3.1 IsContentAccessRisky (flags, risky)
#[rustfmt::skip]
const RISKY: &[(Flags, bool)] = &[
    (Flags::OFFLINE, true),
    (Flags::CLOUD, true),
    (Flags::OFFLINE.with(Flags::CLOUD), true),
    (Flags::NONE, false),
    (Flags::HIDDEN.with(Flags::SYSTEM).with(Flags::REPARSE).with(Flags::DIRECTORY), false),
];

#[test]
fn s01_3_1_content_access_risky() {
    for &(flags, risky) in RISKY {
        assert_eq!(entry("a.txt", flags).content_risky(), risky, "{flags:?}");
    }
}

/// §3.3 (Win32 attributes, flags)
#[rustfmt::skip]
const ATTRIBUTES: &[(u32, Flags)] = &[
    (0x0000_0002, Flags::HIDDEN),
    (0x0000_0004, Flags::SYSTEM),
    (0x0000_0010, Flags::DIRECTORY),
    (0x0000_0400, Flags::REPARSE),
    (0x0000_1000, Flags::OFFLINE),
    (0x0004_0000, Flags::CLOUD),
    (0x0040_0000, Flags::CLOUD),
    // Both recall bits fold into one flag.
    (0x0044_0000, Flags::CLOUD),
    // ARCHIVE, NORMAL, NOT_CONTENT_INDEXED are dropped.
    (0x0000_0020 | 0x0000_0080 | 0x0000_2000, Flags::NONE),
    (0x0000_0016 | 0x0000_0020, Flags::HIDDEN.with(Flags::SYSTEM).with(Flags::DIRECTORY)),
];

#[test]
fn s01_3_3_win32_attributes() {
    for &(attrs, flags) in ATTRIBUTES {
        assert_eq!(Flags::from_win32(attrs), flags, "0x{attrs:08X}");
    }
}
