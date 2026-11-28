//! Spec 01 §13: the view-state model the files carry.
//!
//! Not applicable in Rust: "정렬 null", "넘긴 목록을 나중에 비움" (values are owned), the
//! negative active index (`usize`) and "해시 같음" (`FolderView` is not hashed: `SortSpec` has
//! no `Hash`, and persist-if-changed needs equality only). §13.4's clamp of an out-of-range active index is what
//! `PaneTabsState` does in memory; how a file is read is pinned in `s02_19_view_state_file`
//! (an out-of-range index there reads as 0, not the last tab).
use flexdir_core::persist::{FolderView, GlobalViewState, DEFAULT_COLUMNS, MAX_PANES};
use flexdir_core::sort::{Criterion, SortKey, SortSpec};
use flexdir_core::text::WStr;
use flexdir_core::viewmode::ViewMode;

fn by(criteria: &[(SortKey, bool)]) -> SortSpec {
    SortSpec::new(
        criteria
            .iter()
            .map(|&(key, descending)| Criterion { key, descending })
            .collect(),
    )
    .expect("not empty")
}

fn labels(list: &[&str]) -> Vec<WStr> {
    list.iter().map(|&s| WStr::from(s)).collect()
}

fn view(
    mode: ViewMode,
    sort: &[(SortKey, bool)],
    group: Option<SortKey>,
    collapsed: &[&str],
) -> FolderView {
    FolderView::new(mode, by(sort), group, labels(collapsed))
}

#[test]
fn s01_13_1_default() {
    let d = FolderView::default();
    assert_eq!(d.mode, ViewMode::Details);
    assert_eq!(d.sort, SortSpec::name_ascending());
    assert_eq!(d.group, None);
    assert!(d.collapsed().is_empty());
}

#[test]
fn s01_13_1_empty_sort_is_unrepresentable() {
    assert_eq!(SortSpec::new(vec![]), None);
}

#[test]
fn s01_13_1_mode_change_keeps_sort() {
    let mut v = FolderView::default();
    v.mode = ViewMode::LargeIcons;
    assert_eq!(v.sort, SortSpec::name_ascending());
}

const NAME_UP: &[(SortKey, bool)] = &[(SortKey::Name, false)];
const NAME_DOWN: &[(SortKey, bool)] = &[(SortKey::Name, true)];
const TYPE_NAME: &[(SortKey, bool)] = &[(SortKey::Type, false), (SortKey::Name, false)];
const NAME_TYPE: &[(SortKey, bool)] = &[(SortKey::Name, false), (SortKey::Type, false)];

/// §13.1 equality is content: (a, b, equal)
#[test]
fn s01_13_1_equality() {
    let d = ViewMode::Details;
    let rows = [
        (
            view(d, NAME_UP, None, &[]),
            view(d, NAME_UP, None, &[]),
            true,
        ),
        (
            view(d, NAME_UP, None, &[]),
            view(d, NAME_DOWN, None, &[]),
            false,
        ),
        (
            view(d, TYPE_NAME, None, &[]),
            view(d, NAME_TYPE, None, &[]),
            false,
        ),
        (
            view(d, NAME_UP, None, &[]),
            view(ViewMode::List, NAME_UP, None, &[]),
            false,
        ),
        (
            view(d, NAME_UP, None, &[]),
            view(d, NAME_UP, Some(SortKey::Type), &[]),
            false,
        ),
        (
            view(d, NAME_UP, None, &["ㄴ", "ㄱ"]),
            view(d, NAME_UP, None, &["ㄱ", "ㄴ"]),
            true,
        ),
    ];
    for (a, b, equal) in rows {
        assert_eq!(a == b, equal, "{a:?} vs {b:?}");
    }
}

/// §13.1 collapsed labels: ordinal set (input, normalized)
#[rustfmt::skip]
const COLLAPSED: &[(&[&str], &[&str])] = &[
    (&["ㄱ", "ㄱ"], &["ㄱ"]),
    (&["ㄴ", "ㄱ"], &["ㄱ", "ㄴ"]),
    // Derived from code: ordinal, so upper case first and a surrogate pair before U+FF5E.
    (&["b", "a", "B", "\u{1F600}", "\u{FF5E}"], &["B", "a", "b", "\u{1F600}", "\u{FF5E}"]),
    (&[], &[]),
];

#[test]
fn s01_13_1_collapsed_normalized() {
    for &(input, normalized) in COLLAPSED {
        let mut v = FolderView::default();
        v.set_collapsed(labels(input));
        assert_eq!(v.collapsed(), labels(normalized).as_slice(), "{input:?}");
        assert_eq!(
            view(ViewMode::Details, NAME_UP, None, input).collapsed(),
            labels(normalized).as_slice()
        );
    }
}

#[test]
fn s01_13_2_default_columns() {
    assert_eq!(DEFAULT_COLUMNS, [320.0, 90.0, 120.0, 140.0]);
}

#[test]
fn s01_13_6_default_global() {
    let g = GlobalViewState::default();
    assert_eq!(g.splitter_ratio, 0.5);
    assert_eq!(g.window, None);
    assert_eq!(g.panes, None);
    assert_eq!(g.pane_count, 1);
    assert_eq!(g.row_ratio, 0.5);
    assert!(g.tree_visible);
    assert_eq!(g.tree_width, 220.0);
    assert_eq!(MAX_PANES, 4);
}
