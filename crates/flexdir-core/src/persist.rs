//! Byte codecs for the files in %APPDATA%\flex-dir. Pure: bytes in, domain out, and back.
//! File IO (atomic .tmp replace, .bak move, append) is the executor's; rules are here.
//! Spec 02 §19, 06 §11.5/§12.1, 01 §13.
//!
//! Goal for writing: the C# app (rollback) can read what we write. Byte-identical output is
//! kept where cheap (golden tests), not pursued for its own sake.
//!
//! The view-state model (spec 01 §13) lives here too: it is what `view-state.json` holds, and
//! `state::Content::view` is a `FolderView`.
use crate::location::Location;
use crate::sort::{SortKey, SortSpec};
use crate::text::WStr;
use crate::viewmode::ViewMode;

pub(crate) mod fields;
pub mod json;

mod favorites;
mod logs;
mod settings;
mod view_state;

pub use favorites::{decode_favorites, encode_favorites};
pub use logs::{error_entry, iso_local, perf_line, usage_last_day, usage_line, PerfPoint};
pub use settings::{decode_settings, encode_settings};
pub use view_state::ViewStateDoc;

#[derive(Clone, Debug, PartialEq)]
pub enum Decoded<T> {
    Ok(T),
    /// Not JSON, or the wrong JSON type somewhere: the store moves the file to `.bak`.
    Corrupt,
}

/// What one folder remembers (spec 01 §13.1). Tabs showing the same folder share it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderView {
    pub mode: ViewMode,
    pub sort: SortSpec,
    pub group: Option<SortKey>,
    /// Deduplicated and in ordinal order, so equality is set equality and a save after a
    /// round trip does not see a change.
    collapsed: Vec<WStr>,
}

impl FolderView {
    pub fn new(
        mode: ViewMode,
        sort: SortSpec,
        group: Option<SortKey>,
        collapsed: Vec<WStr>,
    ) -> Self {
        let mut v = FolderView {
            mode,
            sort,
            group,
            collapsed: Vec::new(),
        };
        v.set_collapsed(collapsed);
        v
    }
    pub fn collapsed(&self) -> &[WStr] {
        &self.collapsed
    }
    pub fn set_collapsed(&mut self, mut labels: Vec<WStr>) {
        labels.sort_by(|a, b| a.units().cmp(b.units()));
        labels.dedup();
        self.collapsed = labels;
    }
}

impl Default for FolderView {
    fn default() -> Self {
        FolderView::new(
            ViewMode::Details,
            SortSpec::name_ascending(),
            None,
            Vec::new(),
        )
    }
}

/// Details column widths in pixels: name, size, type, modified (spec 01 §13.2).
pub const DEFAULT_COLUMNS: [f64; 4] = [320.0, 90.0, 120.0, 140.0];

pub const MAX_PANES: u8 = 4;

/// Logical pixels (spec 01 §13.7).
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
    /// The user's title; `None` shows the folder name.
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaneRecord {
    pub tabs: Vec<TabRecord>,
    pub active: usize,
    pub columns: [f64; 4],
}

/// Spec 01 §13.6. Read from a file only with ratios in (0, 1); `panes: None` is "no memory"
/// and differs from an empty list.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalViewState {
    pub splitter_ratio: f64,
    pub window: Option<WindowPlacement>,
    /// May be longer than `pane_count`: folded panes are kept.
    pub panes: Option<Vec<PaneRecord>>,
    pub pane_count: u8,
    pub row_ratio: f64,
    pub tree_visible: bool,
    pub tree_width: f64,
}

impl Default for GlobalViewState {
    fn default() -> Self {
        GlobalViewState {
            splitter_ratio: 0.5,
            window: None,
            panes: None,
            pane_count: 1,
            row_ratio: 0.5,
            tree_visible: true,
            tree_width: 220.0,
        }
    }
}
