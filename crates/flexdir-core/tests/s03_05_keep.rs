//! Spec 03 §5: what a refresh, a watch update and a move do to the selection and anchor.
//! Focus, list notifications and the sort/group/view/pause rows belong to the reducer.
use std::sync::Arc;

use flexdir_core::item::{reconcile, ChangeBatch, Entry, Flags, FolderChange, RowTexts};
use flexdir_core::selection::Selection;
use flexdir_core::sort::{ItemOrder, SortSpec};
use flexdir_core::text::{Name, WStr};

fn entry(name: &str) -> Arc<Entry> {
    let empty: Arc<str> = Arc::from("");
    let texts = RowTexts {
        size: empty.clone(),
        modified: empty.clone(),
        type_name: empty,
    };
    Arc::new(Entry::new(WStr::from(name), 0, None, Flags::NONE, texts))
}

fn name(s: &str) -> Name {
    Name::new(WStr::from(s))
}

fn selected(sel: &Selection) -> Vec<String> {
    let mut v: Vec<String> = sel.names().map(|n| n.raw().to_display()).collect();
    v.sort();
    v
}

/// Selection {a, b} with the anchor on `b`, over the list a, b, c.
fn start() -> (Vec<Arc<Entry>>, Selection) {
    let list = ["a", "b", "c"].map(entry).to_vec();
    let mut sel = Selection::default();
    sel.select_single(&name("a"));
    sel.toggle(&name("b"));
    (list, sel)
}

#[test]
fn s03_5_moving_away_empties_selection_and_anchor() {
    let (_, mut sel) = start();
    sel.clear();
    assert!(sel.is_empty());
    assert_eq!(sel.anchor(), None);
}

/// Same-folder refresh and overflow refresh: only vanished names leave; the anchor goes with them.
#[test]
fn s03_5_refresh_drops_only_vanished_names() {
    let (_, mut sel) = start();
    let reread = ["a", "c"].map(entry);
    sel.retain(reread.iter().map(|e| &e.name));
    assert_eq!(selected(&sel), ["a"]);
    assert_eq!(sel.anchor(), None);

    let (_, mut sel) = start();
    let reread = ["b", "c"].map(entry);
    sel.retain(reread.iter().map(|e| &e.name));
    assert_eq!(selected(&sel), ["b"]);
    assert_eq!(sel.anchor(), Some(&name("b")));
}

/// Watch update: the merge result replaces the selection; a renamed anchor is gone.
#[test]
fn s03_5_watch_update_carries_renames() {
    let (list, mut sel) = start();
    let batch = ChangeBatch::from(&[FolderChange::Renamed {
        old: WStr::from("b"),
        new: WStr::from("b2"),
    }]);
    let current: Vec<Name> = sel.names().cloned().collect();
    let order = ItemOrder {
        sort: SortSpec::name_ascending(),
        folders_first: true,
        by_location: None,
    };
    let r = reconcile(
        &list,
        &current,
        vec![entry("b2")],
        &batch.removals,
        &batch.renames,
        &order,
    );
    sel.replace(r.selection);
    assert_eq!(selected(&sel), ["a", "b2"]);
    assert_eq!(sel.anchor(), None);
}
