//! Byte codecs for the files in %APPDATA%\flex-dir. Pure: bytes in, domain out, and back.
//! File IO (atomic .tmp replace, .bak move, append) is the executor's; rules are here.
//! Spec 02 §19, 06 §11.5/§12.1, 01 §13.
//!
//! Goal for writing: the C# app (rollback) can read what we write. Byte-identical output is
//! kept where cheap (golden tests), not pursued for its own sake.
use crate::location::Location;
use crate::settings::Settings;
use crate::sort::{SortKey, SortSpec};
use crate::text::WStr;
use crate::viewmode::ViewMode;

/// Minimal JSON tree the codecs use (the real crate uses serde_json::Value).
pub mod json {
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Number(f64),
        /// UTF-16 so `\uD800`-style escapes survive (paths with lone surrogates).
        String(Vec<u16>),
        Array(Vec<Value>),
        Object(Vec<(String, Value)>),
    }
    /// System.Text.Json reading rules: BOM ok, comments/trailing commas = failure,
    /// property names case-sensitive, unknown members ignored.
    pub fn parse(bytes: &[u8]) -> Result<Value, ()> {
        todo!()
    }
    /// Indented 2 spaces, CRLF, `": "`, .NET number shape (`220`, `0.5`), .NET escaping.
    pub fn write(v: &Value) -> Vec<u8> {
        todo!()
    }
}

pub enum Decoded<T> {
    Ok(T),
    /// Not JSON / wrong type somewhere: settings & favorites -> move to `.bak`.
    Corrupt,
}

pub fn decode_settings(bytes: &[u8]) -> Decoded<Settings> {
    todo!("driven by settings::SETTINGS rows")
}
pub fn encode_settings(s: &Settings) -> Vec<u8> {
    todo!()
}

pub fn decode_favorites(bytes: &[u8]) -> Decoded<Vec<(Location, String)>> {
    todo!("skip unparsable paths; blank label -> folder name")
}
pub fn encode_favorites(f: &[(Location, String)]) -> Vec<u8> {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderViewState {
    pub mode: ViewMode,
    pub sort: SortSpec,
    pub group: Option<SortKey>,
    pub collapsed: Vec<WStr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowPlacement {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabRecord {
    pub folder: Location,
    pub pinned: bool,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaneRecord {
    pub tabs: Vec<TabRecord>,
    pub active: usize,
    pub columns: [f64; 4],
}

/// Spec 01 §13.6 with its validation: ratios in (0,1) or the whole global is default.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalViewState {
    pub splitter_ratio: f64,
    pub window: Option<WindowPlacement>,
    pub panes: Option<Vec<PaneRecord>>,
    pub pane_count: u8,
    pub row_ratio: f64,
    pub tree_visible: bool,
    pub tree_width: f64,
}

/// The whole view-state.json document, kept as parsed JSON so unknown members and other
/// folders survive a read-modify-write.
pub struct ViewStateDoc {
    root: json::Value,
}

impl ViewStateDoc {
    /// Corrupt file -> empty doc (cache semantics; the next save overwrites, spec 02 §19.5).
    pub fn parse(bytes: &[u8]) -> ViewStateDoc {
        todo!()
    }
    pub fn folder(&self, at: &Location) -> Option<FolderViewState> {
        todo!("key = at.folder_key(); empty sort = no memory")
    }
    pub fn set_folder(&mut self, at: &Location, v: &FolderViewState) {
        todo!("5th view mode: write `mode` as its legacy fallback + `modeEx` (see design.md)")
    }
    pub fn global(&self) -> GlobalViewState {
        todo!("panes vs. legacy leftTabs/leftFolder migration, active-tab follows the tab")
    }
    pub fn set_global(&mut self, g: &GlobalViewState) {
        todo!("legacy six fields always null; panes null when no memory")
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        json::write(&self.root)
    }
}

/// `yyyy-MM-ddTHH:mm:sszzz` + CRLF, one line per day (spec 02 §19.6).
pub fn usage_line(local_iso: &str) -> String {
    todo!()
}
/// Last line's first 10 chars as a date, if any.
pub fn usage_last_day(file: &[u8]) -> Option<String> {
    todo!()
}
/// `{time}\t{recovered|fatal}\t{details}\r\n\r\n` (spec 06 §11.5).
pub fn error_entry(local_iso: &str, recovered: bool, details: &str) -> String {
    todo!()
}
/// `{time}\t{point}\t{ms}\t{budget}\t{ok|over}\r\n` (spec 06 §12.1).
pub fn perf_line(local_iso: &str, point: &str, elapsed_ms: f64, budget_ms: u32) -> String {
    todo!()
}
