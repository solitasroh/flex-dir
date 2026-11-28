//! `view-state.json` (spec 02 §19.5). A cache: a file that does not read is an empty document,
//! never moved to `.bak`.
//!
//! Corrupt means what `JsonSerializer` rejects for the whole `Document` record: bad syntax, an
//! unknown enum name, a wrong JSON type or `null` in a non-nullable member anywhere, in every
//! folder record. A folder record that reads but cannot be used (empty sort) is no memory for
//! that folder only.
use super::fields::{
    array_of, bool_of, enum_of, f64_of, i32_of, is_dotnet_string, named, object_of, text_of, Member,
};
use super::json::{self, Malformed, Number, Value};
use super::{
    FolderView, GlobalViewState, PaneRecord, TabRecord, WindowPlacement, DEFAULT_COLUMNS, MAX_PANES,
};
use crate::location::Location;
use crate::sort::{Criterion, SortKey, SortSpec};
use crate::text::{cmp_ignore_case, WStr};
use crate::viewmode::{spec, ViewMode, VIEW_MODES};

/// C# declaration order: a number in the file is an index here.
const MODES: [ViewMode; 4] = [
    ViewMode::Details,
    ViewMode::List,
    ViewMode::Tiles,
    ViewMode::LargeIcons,
];
const KEYS: [(SortKey, &str); 4] = [
    (SortKey::Name, "Name"),
    (SortKey::Size, "Size"),
    (SortKey::Type, "Type"),
    (SortKey::Modified, "Modified"),
];
const COLUMNS: [&str; 4] = ["name", "size", "type", "modified"];

/// The whole file, kept as parsed JSON so other folders' records survive a read-modify-write
/// untouched. Top-level members other than `global` and `folders` are dropped, as C# does.
pub struct ViewStateDoc {
    global: Value,
    folders: Option<Vec<Member>>,
}

impl ViewStateDoc {
    pub fn parse(bytes: &[u8]) -> ViewStateDoc {
        read(bytes).unwrap_or(ViewStateDoc {
            global: Value::Null,
            folders: None,
        })
    }

    /// Keys compare ordinally against `Location::folder_key`; `None` is no memory.
    pub fn folder(&self, at: &Location) -> Option<FolderView> {
        let key = at.folder_key();
        let (_, record) = self
            .folders
            .as_ref()?
            .iter()
            .find(|(k, _)| k.as_slice() == key.units())?;
        read_folder(record).ok().flatten()
    }

    pub fn set_folder(&mut self, at: &Location, v: &FolderView) {
        let key = at.folder_key().units().to_vec();
        let record = write_folder(v);
        let folders = self.folders.get_or_insert_with(Vec::new);
        match folders.iter_mut().find(|(k, _)| *k == key) {
            Some((_, slot)) => *slot = record,
            None => folders.push((key, record)),
        }
    }

    /// Never "nothing": a missing or invalid global is the default (spec 02 §19.5 rule 1).
    pub fn global(&self) -> GlobalViewState {
        read_global(&self.global).unwrap_or_default()
    }

    pub fn set_global(&mut self, g: &GlobalViewState) {
        self.global = write_global(g);
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let folders = self.folders.clone().map_or(Value::Null, Value::Object);
        json::write(&json::object(vec![
            ("global", self.global.clone()),
            ("folders", folders),
        ]))
    }
}

/// Last occurrence of a member read with `read`; missing and `null` are both `None`.
fn last<'a, T>(
    members: &'a [Member],
    name: &'a str,
    read: impl Fn(&'a Value) -> Result<Option<T>, Malformed>,
) -> Result<Option<T>, Malformed> {
    let mut out = None;
    for v in named(members, name) {
        out = read(v)?;
    }
    Ok(out)
}

/// A non-nullable .NET member: `null` fails the file, a missing one reads as the default.
fn required<T>(
    read: impl Fn(&Value) -> Result<Option<T>, Malformed>,
) -> impl Fn(&Value) -> Result<Option<T>, Malformed> {
    move |v| read(v)?.ok_or(Malformed).map(Some)
}

fn list<'a, T>(
    v: &'a Value,
    item: impl Fn(&'a Value) -> Result<T, Malformed>,
) -> Result<Option<Vec<T>>, Malformed> {
    array_of(v)?
        .map(|items| items.iter().map(item).collect())
        .transpose()
}

fn read(bytes: &[u8]) -> Result<ViewStateDoc, Malformed> {
    let root = json::parse(bytes)?;
    let mut doc = ViewStateDoc {
        global: Value::Null,
        folders: None,
    };
    let Some(members) = object_of(&root)? else {
        return Ok(doc);
    };
    for v in named(members, "global") {
        read_global(v)?;
        doc.global = v.clone();
    }
    for v in named(members, "folders") {
        doc.folders = match object_of(v)? {
            None => None,
            Some(records) => {
                let mut kept: Vec<Member> = Vec::new();
                for (key, record) in records {
                    if !is_dotnet_string(key) {
                        return Err(Malformed);
                    }
                    read_folder(record)?;
                    match kept.iter_mut().find(|(k, _)| k == key) {
                        Some((_, slot)) => *slot = record.clone(),
                        None => kept.push((key.clone(), record.clone())),
                    }
                }
                Some(kept)
            }
        };
    }
    Ok(doc)
}

fn index<T: Copy>(table: &[T], i: i32) -> Option<T> {
    usize::try_from(i).ok().and_then(|i| table.get(i)).copied()
}

/// `Err` = the file is corrupt; `Ok(None)` = no usable memory for this folder. A `null`
/// record or sort entry (the C# store throws) and an undefined enum number (C# keeps it, Rust
/// cannot) are no memory too.
fn read_folder(v: &Value) -> Result<Option<FolderView>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    let mode_names = MODES.map(|m| spec(m).json);
    let key_names = KEYS.map(|k| k.1);
    let mode = last(m, "mode", required(|v| enum_of(v, &mode_names)))?.unwrap_or(0);
    let sort = last(m, "sort", |v| list(v, read_criterion))?;
    let group = last(m, "groupBy", |v| enum_of(v, &key_names))?;
    let collapsed = last(m, "collapsed", |v| list(v, text_of))?;
    let mode_ex = named(m, "modeEx").last().and_then(|v| match v {
        Value::String(s) => VIEW_MODES
            .iter()
            .find(|r| cmp_ignore_case(s, &r.json.encode_utf16().collect::<Vec<u16>>()).is_eq())
            .map(|r| r.mode),
        _ => None,
    });

    let Some(mode) = mode_ex.or_else(|| index(&MODES, mode)) else {
        return Ok(None);
    };
    let Some(sort) = sort
        .and_then(|c| c.into_iter().collect::<Option<Vec<Criterion>>>())
        .and_then(SortSpec::new)
    else {
        return Ok(None);
    };
    let group = match group {
        None => None,
        Some(i) => match index(&KEYS, i) {
            Some((key, _)) => Some(key),
            None => return Ok(None),
        },
    };
    let collapsed = collapsed
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .map(WStr::from_units)
        .collect();
    Ok(Some(FolderView::new(mode, sort, group, collapsed)))
}

fn read_criterion(v: &Value) -> Result<Option<Criterion>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    let key_names = KEYS.map(|k| k.1);
    let key = last(m, "key", required(|v| enum_of(v, &key_names)))?.unwrap_or(0);
    let descending = last(m, "descending", required(bool_of))?.unwrap_or(false);
    Ok(index(&KEYS, key).map(|(key, _)| Criterion { key, descending }))
}

fn read_columns(v: &Value) -> Result<Option<[f64; 4]>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    let mut columns = [0.0; 4];
    for (slot, name) in columns.iter_mut().zip(COLUMNS) {
        *slot = last(m, name, required(f64_of))?.unwrap_or(0.0);
    }
    Ok(Some(columns))
}

fn read_window(v: &Value) -> Result<Option<WindowPlacement>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    let number = |name| Ok::<f64, Malformed>(last(m, name, required(f64_of))?.unwrap_or(0.0));
    Ok(Some(WindowPlacement {
        x: number("x")?,
        y: number("y")?,
        w: number("width")?,
        h: number("height")?,
        maximized: last(m, "maximized", required(bool_of))?.unwrap_or(false),
    }))
}

struct RawTab<'a> {
    folder: Option<&'a [u16]>,
    pinned: Option<bool>,
    title: Option<&'a [u16]>,
}

struct RawTabs<'a> {
    tabs: Option<Vec<Option<RawTab<'a>>>>,
    active: Option<i32>,
}

struct RawPane<'a> {
    tabs: Option<RawTabs<'a>>,
    columns: Option<[f64; 4]>,
}

fn read_tab(v: &Value) -> Result<Option<RawTab<'_>>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    Ok(Some(RawTab {
        folder: last(m, "folder", text_of)?,
        pinned: last(m, "isPinned", bool_of)?,
        title: last(m, "title", text_of)?,
    }))
}

fn read_tabs(v: &Value) -> Result<Option<RawTabs<'_>>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    Ok(Some(RawTabs {
        tabs: last(m, "tabs", |v| list(v, read_tab))?,
        active: last(m, "activeIndex", i32_of)?,
    }))
}

fn read_pane(v: &Value) -> Result<Option<RawPane<'_>>, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(None);
    };
    Ok(Some(RawPane {
        tabs: last(m, "tabs", read_tabs)?,
        columns: last(m, "columns", read_columns)?,
    }))
}

/// Spec 02 §19.5 rule 3. The active tab follows the tab, not its number: the tab that sat at
/// `activeIndex` keeps the mark after unreadable tabs drop out; otherwise the first tab is
/// active (also when the number is out of range).
fn to_tabs(raw: Option<&RawTabs>, legacy: Option<&[u16]>) -> Option<(Vec<TabRecord>, usize)> {
    let Some(records) = raw.and_then(|r| r.tabs.as_ref()) else {
        let folder = Location::parse(legacy?).ok()?;
        let tab = TabRecord {
            folder,
            pinned: false,
            title: None,
        };
        return Some((vec![tab], 0));
    };
    let wanted = raw.and_then(|r| r.active).unwrap_or(0);
    let mut tabs = Vec::new();
    let mut active = None;
    // A null tab throws in the C# store; it is skipped like an unreadable folder.
    for (i, rec) in records.iter().enumerate() {
        let Some(rec) = rec else { continue };
        let Some(folder) = rec.folder.and_then(|f| Location::parse(f).ok()) else {
            continue;
        };
        if i32::try_from(i) == Ok(wanted) {
            active = Some(tabs.len());
        }
        tabs.push(TabRecord {
            folder,
            pinned: rec.pinned.unwrap_or(false),
            title: rec.title.map(String::from_utf16_lossy),
        });
    }
    (!tabs.is_empty()).then(|| (tabs, active.unwrap_or(0)))
}

fn pane(tabs: (Vec<TabRecord>, usize), columns: Option<[f64; 4]>) -> PaneRecord {
    PaneRecord {
        tabs: tabs.0,
        active: tabs.1,
        columns: columns.unwrap_or(DEFAULT_COLUMNS),
    }
}

/// Spec 02 §19.5 전역 상태 읽기 규칙. Every member is type-checked before any rule applies.
fn read_global(v: &Value) -> Result<GlobalViewState, Malformed> {
    let Some(m) = object_of(v)? else {
        return Ok(GlobalViewState::default());
    };
    let splitter = last(m, "splitterRatio", required(f64_of))?.unwrap_or(0.0);
    let window = last(m, "window", read_window)?;
    let left_folder = last(m, "leftFolder", text_of)?;
    let right_folder = last(m, "rightFolder", text_of)?;
    let tree_visible = last(m, "treeVisible", bool_of)?;
    let tree_width = last(m, "treeWidth", f64_of)?;
    let left_columns = last(m, "leftColumns", read_columns)?;
    let right_columns = last(m, "rightColumns", read_columns)?;
    let left_tabs = last(m, "leftTabs", read_tabs)?;
    let right_tabs = last(m, "rightTabs", read_tabs)?;
    let panes = last(m, "panes", |v| list(v, read_pane))?;
    let pane_count = last(m, "paneCount", i32_of)?;
    let row_ratio = last(m, "rowRatio", f64_of)?.unwrap_or(0.5);

    // `!(0 < r < 1)` so NaN fails too: the whole global falls back, window and panes included.
    let in_range = |r: f64| r > 0.0 && r < 1.0;
    if !in_range(splitter) || !in_range(row_ratio) {
        return Ok(GlobalViewState::default());
    }
    let (panes, count) = match panes {
        Some(records) => {
            // A null pane throws in the C# store; it is skipped like a pane with no tabs.
            let panes: Vec<PaneRecord> = records
                .iter()
                .flatten()
                .filter_map(|p| to_tabs(p.tabs.as_ref(), None).map(|t| pane(t, p.columns)))
                .collect();
            if panes.is_empty() {
                (None, pane_count.unwrap_or(1))
            } else {
                let n = i32::try_from(panes.len()).unwrap_or(i32::MAX);
                (Some(panes), pane_count.unwrap_or(n))
            }
        }
        None => {
            // Files from before panes were always split in two (spec 02 §19.5 rule 2).
            let left = to_tabs(left_tabs.as_ref(), left_folder).map(|t| pane(t, left_columns));
            let right = to_tabs(right_tabs.as_ref(), right_folder).map(|t| pane(t, right_columns));
            if left.is_none() && right.is_none() {
                (None, pane_count.unwrap_or(1))
            } else {
                (
                    Some(left.into_iter().chain(right).collect()),
                    pane_count.unwrap_or(2),
                )
            }
        }
    };
    Ok(GlobalViewState {
        splitter_ratio: splitter,
        window,
        panes,
        pane_count: count.clamp(1, i32::from(MAX_PANES)) as u8,
        row_ratio,
        tree_visible: tree_visible.unwrap_or(true),
        tree_width: tree_width.unwrap_or(220.0),
    })
}

fn number(v: f64) -> Value {
    Value::Number(Number::from_f64(v))
}

fn int(v: usize) -> Value {
    Value::Number(Number::from_i64(i64::try_from(v).unwrap_or(i64::MAX)))
}

/// C# record order. The six legacy members are always null; default columns are null.
fn write_global(g: &GlobalViewState) -> Value {
    let window = g.window.as_ref().map_or(Value::Null, |w| {
        json::object(vec![
            ("x", number(w.x)),
            ("y", number(w.y)),
            ("width", number(w.w)),
            ("height", number(w.h)),
            ("maximized", Value::Bool(w.maximized)),
        ])
    });
    let panes = g.panes.as_ref().map_or(Value::Null, |panes| {
        Value::Array(panes.iter().map(write_pane).collect())
    });
    json::object(vec![
        ("splitterRatio", number(g.splitter_ratio)),
        ("window", window),
        ("leftFolder", Value::Null),
        ("rightFolder", Value::Null),
        ("treeVisible", Value::Bool(g.tree_visible)),
        ("treeWidth", number(g.tree_width)),
        ("leftColumns", Value::Null),
        ("rightColumns", Value::Null),
        ("leftTabs", Value::Null),
        ("rightTabs", Value::Null),
        ("panes", panes),
        ("paneCount", int(usize::from(g.pane_count))),
        ("rowRatio", number(g.row_ratio)),
    ])
}

fn write_pane(p: &PaneRecord) -> Value {
    let tabs = p
        .tabs
        .iter()
        .map(|t| {
            json::object(vec![
                ("folder", Value::String(t.folder.display().units().to_vec())),
                (
                    "isPinned",
                    if t.pinned {
                        Value::Bool(true)
                    } else {
                        Value::Null
                    },
                ),
                (
                    "title",
                    t.title.as_deref().map_or(Value::Null, json::string),
                ),
            ])
        })
        .collect();
    let columns = if p.columns == DEFAULT_COLUMNS {
        Value::Null
    } else {
        json::object(
            COLUMNS
                .iter()
                .zip(p.columns)
                .map(|(&n, w)| (n, number(w)))
                .collect(),
        )
    };
    json::object(vec![
        (
            "tabs",
            json::object(vec![
                ("tabs", Value::Array(tabs)),
                ("activeIndex", int(p.active)),
            ]),
        ),
        ("columns", columns),
    ])
}

/// A mode the C# app does not know goes out as its legacy name plus `modeEx`, so a rolled-back
/// app reads the nearest old view instead of discarding the whole file.
fn write_folder(v: &FolderView) -> Value {
    let row = spec(v.mode);
    let mut members = vec![("mode", json::string(row.legacy_json.unwrap_or(row.json)))];
    if row.legacy_json.is_some() {
        members.push(("modeEx", json::string(row.json)));
    }
    let key_name = |k: SortKey| KEYS.iter().find(|r| r.0 == k).expect("every key").1;
    let sort = v
        .sort
        .criteria()
        .iter()
        .map(|c| {
            json::object(vec![
                ("key", json::string(key_name(c.key))),
                ("descending", Value::Bool(c.descending)),
            ])
        })
        .collect();
    members.push(("sort", Value::Array(sort)));
    members.push((
        "groupBy",
        v.group.map_or(Value::Null, |g| json::string(key_name(g))),
    ));
    let collapsed = if v.collapsed().is_empty() {
        Value::Null
    } else {
        Value::Array(
            v.collapsed()
                .iter()
                .map(|l| Value::String(l.units().to_vec()))
                .collect(),
        )
    };
    members.push(("collapsed", collapsed));
    json::object(members)
}
