//! Spec 02 §19.5 `view-state.json`. Expectations come from `JsonViewStateStore` itself
//! (`tools/persist-probe` at tag v1.0.1, System.Text.Json 10.0): `fixtures/persist/view-state`; `cs-*` cases
//! are the inputs of `JsonViewStateStoreTests`.
//!
//! Not applicable here (the executor's single save worker): only `view-state.json` left after
//! a save, the folder being created, the write lock, a cancelled token.
//!
//! Every case file also carries a `\\?\C:\PROBE` folder record: when it reads as `null`, the
//! whole file was corrupt (the store reads a corrupt file as an empty document).
use std::fs;
use std::path::Path;

use flexdir_core::location::Location;
use flexdir_core::persist::json::{self, Number, Value};
use flexdir_core::persist::{FolderView, GlobalViewState, ViewStateDoc};
use flexdir_core::sort::{Criterion, SortKey, SortSpec};
use flexdir_core::text::WStr;
use flexdir_core::viewmode::{spec, ViewMode};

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

fn unesc(s: &str) -> Vec<u16> {
    let body = &s[1..s.len() - 1];
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        if let Some(hex) = rest.strip_prefix("\\u") {
            out.push(u16::from_str_radix(&hex[..4], 16).unwrap());
            rest = &hex[4..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c as u16);
            rest = &rest[1..];
        }
    }
    out
}

fn d(v: f64) -> String {
    Number::from_f64(v).text().to_string()
}

fn dump_global(g: &GlobalViewState) -> String {
    let window = g.window.as_ref().map_or("none".to_string(), |w| {
        format!(
            "{},{},{},{},{}",
            d(w.x),
            d(w.y),
            d(w.w),
            d(w.h),
            w.maximized
        )
    });
    let panes = g.panes.as_ref().map_or("none".to_string(), |panes| {
        let panes: Vec<String> = panes
            .iter()
            .map(|p| {
                let tabs: Vec<String> = p
                    .tabs
                    .iter()
                    .map(|t| {
                        let title = t.title.as_ref().map_or("null".to_string(), |s| {
                            esc(&s.encode_utf16().collect::<Vec<u16>>())
                        });
                        format!("{}/{}/{}", esc(t.folder.display().units()), t.pinned, title)
                    })
                    .collect();
                let c = p.columns;
                format!(
                    "tabs={} active={} cols={},{},{},{}",
                    tabs.join(","),
                    p.active,
                    d(c[0]),
                    d(c[1]),
                    d(c[2]),
                    d(c[3])
                )
            })
            .collect();
        format!("[{}]", panes.join(";"))
    });
    format!(
        "ratio={} window={} panes={} count={} row={} tree={} width={}",
        d(g.splitter_ratio),
        window,
        panes,
        g.pane_count,
        d(g.row_ratio),
        g.tree_visible,
        d(g.tree_width)
    )
}

fn dump_folder(f: Option<&FolderView>) -> String {
    let Some(f) = f else {
        return "null".to_string();
    };
    let sort: Vec<String> = f
        .sort
        .criteria()
        .iter()
        .map(|c| format!("{:?}:{}", c.key, if c.descending { "desc" } else { "asc" }))
        .collect();
    let collapsed: Vec<String> = f.collapsed().iter().map(|l| esc(l.units())).collect();
    format!(
        "mode={} sort={} group={} collapsed=[{}]",
        spec(f.mode).json,
        sort.join(","),
        f.group.map_or("null".to_string(), |g| format!("{g:?}")),
        collapsed.join(",")
    )
}

fn at(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).expect("valid path")
}

fn by(criteria: &[(SortKey, bool)]) -> SortSpec {
    SortSpec::new(
        criteria
            .iter()
            .map(|&(key, descending)| Criterion { key, descending })
            .collect(),
    )
    .expect("not empty")
}

/// §19.5 전역 상태 테스트 고정값: the `global` member, and the global as read.
#[rustfmt::skip]
const GLOBALS: &[(&str, &str)] = &[
    (r#"{ "splitterRatio": 0.4, "leftFolder": "C:\\Temp" }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CTemp"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftFolder": "C:\\Temp", "rightFolder": "D:\\" }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CTemp"/false/null active=0 cols=320,90,120,140;tabs="D:\u005C"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftTabs": {"tabs": [{"folder": "C:\\Left"}]}, "rightTabs": {"tabs": [{"folder": "D:\\Right"}]} }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CLeft"/false/null active=0 cols=320,90,120,140;tabs="D:\u005CRight"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftTabs": {"tabs": [{"folder": "C:\\Left"}]}, "rightTabs": {"tabs": [{"folder": "D:\\Right"}]}, "leftColumns": {"name": 400, "size": 70, "type": 200, "modified": 180}, "rightColumns": {"name": 200, "size": 60, "type": 90, "modified": 100} }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CLeft"/false/null active=0 cols=400,70,200,180;tabs="D:\u005CRight"/false/null active=0 cols=200,60,90,100] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4 }"#,
        "ratio=0.4 window=none panes=none count=1 row=0.5 tree=true width=220"),
    (r#"{ "splitterRatio": 0.4, "paneCount": 1, "panes": [{"tabs": {"tabs": [{"folder": "C:\\Shown"}]}}, {"tabs": {"tabs": [{"folder": "C:\\Folded"}]}}] }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CShown"/false/null active=0 cols=320,90,120,140;tabs="C:\u005CFolded"/false/null active=0 cols=320,90,120,140] count=1 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "paneCount": 9, "panes": [{"tabs": {"tabs": [{"folder": "C:\\Kept"}]}}] }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CKept"/false/null active=0 cols=320,90,120,140] count=4 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "rowRatio": -3, "treeWidth": 300 }"#,
        "ratio=0.5 window=none panes=none count=1 row=0.5 tree=true width=220"),
    (r#"{ "splitterRatio": -3, "treeWidth": 300 }"#,
        "ratio=0.5 window=none panes=none count=1 row=0.5 tree=true width=220"),
    (r#"{ "splitterRatio": 0.4, "leftFolder": "C:\\Old", "leftTabs": {"tabs": [{"folder": "C:\\New"}]} }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CNew"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftTabs": {"tabs": [{"folder": "C:\\Old"}]}, "panes": [{"tabs": {"tabs": [{"folder": "C:\\New"}]}}] }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CNew"/false/null active=0 cols=320,90,120,140] count=1 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftTabs": {"tabs": [{"folder": ""}, {"folder": "C:\\Good"}], "activeIndex": 1} }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CGood"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "paneCount": 2, "panes": [{"tabs": {"tabs": [{"folder": ""}]}}, {"tabs": {"tabs": [{"folder": "C:\\Good"}]}}] }"#,
        r#"ratio=0.4 window=none panes=[tabs="C:\u005CGood"/false/null active=0 cols=320,90,120,140] count=2 row=0.5 tree=true width=220"#),
    (r#"{ "splitterRatio": 0.4, "leftTabs": {"tabs": [{"folder": ""}]} }"#,
        "ratio=0.4 window=none panes=none count=1 row=0.5 tree=true width=220"),
];

#[test]
fn s02_19_5_global_table() {
    for &(global, expected) in GLOBALS {
        let doc = ViewStateDoc::parse(format!(r#"{{"global": {global}}}"#).as_bytes());
        assert_eq!(dump_global(&doc.global()), expected, "{global}");
    }
}

/// Spec 01 §13.6 ratio check, as a file read sees it (number text, kept). NaN cannot be
/// written in JSON; infinity comes from out-of-range text.
#[rustfmt::skip]
const RATIOS: &[(&str, bool)] = &[
    ("0", false), ("1", false), ("-3", false), ("1.5", false), ("1e400", false), ("-0", false),
    ("0.01", true), ("0.5", true), ("0.99", true),
];

/// Spec 01 §13.6 visible pane count, clamped (number text, count).
#[rustfmt::skip]
const COUNTS: &[(&str, u8)] = &[("0", 1), ("-3", 1), ("5", 4), ("2147483647", 4), ("3", 3)];

#[test]
fn s02_19_5_ratio_and_count_rules() {
    for &(r, kept) in RATIOS {
        for member in ["splitterRatio", "rowRatio"] {
            let other = if member == "rowRatio" {
                r#""splitterRatio": 0.5, "#
            } else {
                ""
            };
            let doc = format!(r#"{{"global": {{{other}"{member}": {r}, "treeWidth": 300}}}}"#);
            let g = ViewStateDoc::parse(doc.as_bytes()).global();
            assert_eq!(g.tree_width == 300.0, kept, "{member} {r}");
        }
    }
    for &(n, count) in COUNTS {
        let doc = format!(r#"{{"global": {{"splitterRatio": 0.5, "paneCount": {n}}}}}"#);
        assert_eq!(
            ViewStateDoc::parse(doc.as_bytes()).global().pane_count,
            count,
            "{n}"
        );
    }
}

/// §19.5 전역 상태 읽기 규칙 1: no `global` reads as the default, never as nothing.
#[test]
fn s02_19_5_missing_global_is_default() {
    for doc in [&b"{}"[..], b"{\"global\": null}", b"", b"{ broken"] {
        assert_eq!(
            ViewStateDoc::parse(doc).global(),
            GlobalViewState::default()
        );
    }
}

/// §19.5 폴더 기록: an empty sort is no memory for that folder only; a file from before
/// grouping reads with grouping off.
#[test]
fn s02_19_5_folder_examples() {
    let doc = ViewStateDoc::parse(
        br#"{ "folders": { "\\\\?\\C:\\TEMP\\DOCS": { "mode": "Tiles", "sort": [] },
                         "\\\\?\\C:\\TEMP\\OLD": { "mode": "Tiles", "sort": [ { "key": "Size", "descending": true } ] } } }"#,
    );
    assert_eq!(doc.folder(&at(r"C:\Temp\Docs")), None);
    let old = doc.folder(&at(r"C:\Temp\Old")).expect("remembered");
    assert_eq!(
        old,
        FolderView::new(ViewMode::Tiles, by(&[(SortKey::Size, true)]), None, vec![])
    );
}

/// §19.5 폴더 키: the internal value upper-cased, compared ordinally.
#[test]
fn s02_19_5_folder_key() {
    let mut doc = ViewStateDoc::parse(b"");
    let photos = FolderView::new(
        ViewMode::LargeIcons,
        by(&[(SortKey::Modified, true)]),
        None,
        vec![],
    );
    doc.set_folder(&at(r"C:\Temp\Photos"), &photos);
    let text = String::from_utf8(doc.to_bytes()).unwrap();
    assert!(text.contains(r#""\\\\?\\C:\\TEMP\\PHOTOS": {"#), "{text}");
    let reread = ViewStateDoc::parse(text.as_bytes());
    assert_eq!(reread.folder(&at(r"c:\temp\photos")), Some(photos));
    assert_eq!(
        reread.folder(&at(r"\\server\share\dir")),
        None,
        "UNC key is \\\\?\\UNC\\SERVER\\SHARE\\DIR"
    );
}

/// §19.5 폴더·전역 쓰기: other folders stay, a known folder is replaced in place, a new one
/// is appended, and `global` comes first.
#[test]
fn s02_19_5_read_modify_write() {
    let mut doc = ViewStateDoc::parse(
        br#"{"folders": {"\\\\?\\C:\\A": {"mode": "List", "sort": [{"key": "Name"}]},
                         "\\\\?\\C:\\B": {"mode": "Tiles", "sort": [{"key": "Size"}]}}}"#,
    );
    let details = FolderView::default();
    doc.set_folder(&at(r"c:\a"), &details);
    doc.set_folder(&at(r"C:\C"), &details);
    let reread = ViewStateDoc::parse(&doc.to_bytes());
    assert_eq!(reread.folder(&at(r"C:\A")), Some(details.clone()));
    assert_eq!(
        reread.folder(&at(r"C:\B")),
        Some(FolderView::new(
            ViewMode::Tiles,
            by(&[(SortKey::Size, false)]),
            None,
            vec![]
        ))
    );
    assert_eq!(reread.folder(&at(r"C:\C")), Some(details));
    let text = String::from_utf8(doc.to_bytes()).unwrap();
    let (a, b, c) = (
        text.find(r"C:\\A").unwrap(),
        text.find(r"C:\\B").unwrap(),
        text.find(r"C:\\C").unwrap(),
    );
    assert!(a < b && b < c, "order kept: {text}");
    assert!(text.starts_with("{\r\n  \"global\": null,"), "{text}");
}

/// §19.5 함정: a corrupt file reads as empty and the next save keeps only the new change.
#[test]
fn s02_19_5_corrupt_file_then_save() {
    let mut doc = ViewStateDoc::parse(br#"{"folders": {"\\\\?\\C:\\A": {"mode": "Nope"}}}"#);
    assert_eq!(doc.folder(&at(r"C:\A")), None);
    doc.set_folder(&at(r"C:\B"), &FolderView::default());
    let reread = ViewStateDoc::parse(&doc.to_bytes());
    assert_eq!(reread.folder(&at(r"C:\B")), Some(FolderView::default()));
    assert_eq!(reread.folder(&at(r"C:\A")), None);
}

/// §19.5 전역 쓰기: legacy fields always null, `panes` null when there is no memory, `isPinned`
/// only when pinned, default columns as null.
#[test]
fn s02_19_5_global_write_shape() {
    let mut doc =
        ViewStateDoc::parse(br#"{"global": {"splitterRatio": 0.3, "leftFolder": "C:\\Old"}}"#);
    doc.set_global(&GlobalViewState::default());
    let text = String::from_utf8(doc.to_bytes()).unwrap();
    for field in [
        "leftFolder",
        "rightFolder",
        "leftColumns",
        "rightColumns",
        "leftTabs",
        "rightTabs",
        "panes",
    ] {
        assert!(
            text.contains(&format!("\"{field}\": null")),
            "{field} in {text}"
        );
    }
}

/// Architecture §6.2-(2): a mode the C# app does not know is written as its legacy name plus
/// `modeEx`, and `modeEx` wins on read when it names a mode. The C# store ignores `modeEx`.
#[test]
fn s02_19_5_mode_ex() {
    let doc = ViewStateDoc::parse(
        br#"{"folders": {"\\\\?\\C:\\A": {"mode": "Tiles", "modeEx": "list", "sort": [{"key": "Name"}]},
                         "\\\\?\\C:\\B": {"mode": "Tiles", "modeEx": "SmallIcons", "sort": [{"key": "Name"}]}}}"#,
    );
    assert_eq!(
        doc.folder(&at(r"C:\A")).map(|v| v.mode),
        Some(ViewMode::List)
    );
    assert_eq!(
        doc.folder(&at(r"C:\B")).map(|v| v.mode),
        Some(ViewMode::Tiles),
        "unknown modeEx"
    );
}

/// The C# store throws `NullReferenceException` on a `null` record, sort entry, pane or tab;
/// Rust reads no memory for that folder and skips that pane or tab. It keeps undefined enum
/// numbers (`"mode": 99`), which Rust cannot hold: that folder reads as no memory. A `null`
/// collapsed label is dropped.
#[rustfmt::skip]
const DEVIATIONS: &[(&str, &str, &str)] = &[
    ("f-record-null.json", "folder", "null"),
    ("f-sort-element-null.json", "folder", "null"),
    ("f-mode-int-99.json", "folder", "null"),
    ("f-mode-int-negative.json", "folder", "null"),
    ("f-mode-string-99.json", "folder", "null"),
    ("f-sort-key-99.json", "folder", "null"),
    ("f-group-int-99.json", "folder", "null"),
    ("f-collapsed-element-null.json", "folder", r#"mode=Details sort=Name:asc group=Name collapsed=["a"]"#),
    ("g-panes-tab-null.json", "global", r#"ratio=0.5 window=none panes=[tabs="C:\u005Cc"/false/null active=0 cols=320,90,120,140] count=1 row=0.5 tree=true width=220"#),
    ("g-panes-element-null.json", "global", r#"ratio=0.5 window=none panes=[tabs="C:\u005Cc"/false/null active=0 cols=320,90,120,140] count=1 row=0.5 tree=true width=220"#),
];

#[test]
fn s02_19_5_matches_csharp_store() {
    let dir = Path::new(FIXTURES).join("view-state");
    let expected = fs::read_to_string(dir.join("expected.tsv")).unwrap();
    let mut files = std::collections::BTreeSet::new();
    for line in expected.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        let (name, kind) = (cols[0], cols[1]);
        files.insert(name);
        let doc = ViewStateDoc::parse(&fs::read(dir.join("cases").join(name)).unwrap());
        let (got, csharp) = match kind {
            "global" => (dump_global(&doc.global()), cols[2]),
            _ => {
                let key = Location::parse(&unesc(cols[2])).expect("key parses");
                (dump_folder(doc.folder(&key).as_ref()), cols[3])
            }
        };
        let want = DEVIATIONS
            .iter()
            .find(|(n, k, _)| {
                *n == name && *k == kind && (kind == "global" || cols[2].ends_with("K\""))
            })
            .map_or(csharp, |(_, _, rust)| rust);
        assert_eq!(got, want, "{name} {kind} {}", cols.get(2).unwrap_or(&""));
    }
    assert_eq!(
        files.len(),
        fs::read_dir(dir.join("cases")).unwrap().count()
    );
}

/// Files the C# store wrote: unchanged they are written back as they are, and building the
/// same state from scratch writes the same bytes.
#[test]
fn s02_19_5_matches_csharp_output() {
    let dir = Path::new(FIXTURES).join("golden/view-state");
    let mut seen = 0;
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let bytes = fs::read(&path).unwrap();
        let doc = ViewStateDoc::parse(&bytes);
        assert_eq!(doc.to_bytes(), bytes, "{name} unchanged");

        let Value::Object(root) = json::parse(&bytes).unwrap() else {
            panic!("{name}: object")
        };
        let mut fresh = ViewStateDoc::parse(b"");
        for (key, value) in &root {
            match (String::from_utf16(key).unwrap().as_str(), value) {
                ("global", Value::Null) | ("folders", Value::Null) => {}
                ("global", _) => fresh.set_global(&doc.global()),
                ("folders", Value::Object(folders)) => {
                    for (k, _) in folders {
                        let at = Location::parse(k).unwrap();
                        fresh.set_folder(&at, &doc.folder(&at).expect("remembered"));
                    }
                }
                (other, _) => panic!("{name}: unexpected {other}"),
            }
        }
        assert_eq!(
            String::from_utf8(fresh.to_bytes()).unwrap(),
            String::from_utf8(bytes).unwrap(),
            "{name} rebuilt"
        );
        seen += 1;
    }
    assert_eq!(seen, 6, "golden view-state files");
}

/// Labels and titles with an unpaired surrogate are written as U+FFFD, as the C# writer does,
/// so the C# app can still read the file after a rollback (its reader rejects the escape).
#[test]
fn s02_19_5_unpaired_surrogate_written_as_replacement() {
    let mut doc = ViewStateDoc::parse(b"");
    let mut label = vec![0xD83D];
    label.extend("x".encode_utf16());
    doc.set_folder(
        &at(r"C:\A"),
        &FolderView::new(
            ViewMode::Details,
            by(&[(SortKey::Name, false)]),
            Some(SortKey::Name),
            vec![WStr::from(label)],
        ),
    );
    let text = String::from_utf8(doc.to_bytes()).unwrap();
    assert!(text.contains(r#""\uFFFDx""#), "{text}");
}

/// A file Rust wrote (`rust-written/rust.json`: four modes, fractions, folded pane, unpaired
/// surrogates) as the C# store reads it after a rollback.
#[test]
fn s02_19_5_csharp_reads_rust_output() {
    let dir = Path::new(FIXTURES).join("view-state");
    let bytes = fs::read(dir.join("rust-written/rust.json")).unwrap();
    let doc = ViewStateDoc::parse(&bytes);
    let csharp = fs::read_to_string(dir.join("rust-written.tsv")).unwrap();
    let mut fresh = ViewStateDoc::parse(b"");
    fresh.set_global(&doc.global());
    for line in csharp.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        match cols[1] {
            "global" => assert_eq!(dump_global(&doc.global()), cols[2], "global"),
            _ => {
                let at = Location::parse(&unesc(cols[2])).unwrap();
                let view = doc.folder(&at);
                assert_eq!(dump_folder(view.as_ref()), cols[3], "{}", cols[2]);
                fresh.set_folder(&at, &view.expect("remembered"));
            }
        }
    }
    assert_eq!(fresh.to_bytes(), bytes, "the file is what Rust writes");
}
