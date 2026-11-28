//! Spec 03 §23: the tab title a pane carries, and §1 the address cells.
use flexdir_core::effect::Slot;
use flexdir_core::persist::{GlobalViewState, PaneRecord, TabRecord, DEFAULT_COLUMNS};
use flexdir_core::settings::Settings;
use flexdir_core::testing::{loc, Harness};

fn title(h: &Harness) -> String {
    h.view().panes[0].tabs[0].title.clone()
}

/// Folder name, else the pending folder's name, else empty.
#[test]
fn s03_23_title_is_the_folder_name() {
    let tab = |path: &str| TabRecord {
        folder: loc(path),
        pinned: false,
        title: None,
    };
    let saved = GlobalViewState {
        panes: Some(vec![PaneRecord {
            tabs: vec![tab("C:\\shown"), tab("D:\\restored\\later")],
            active: 0,
            columns: DEFAULT_COLUMNS,
        }]),
        ..GlobalViewState::default()
    };
    let mut restored = Harness::restored(Some(saved), Settings::default());
    let later = restored.view().panes[0].tabs[1].clone();
    assert_eq!(later.title, "later");
    assert_eq!(
        restored.take_effects().count(later.id, Slot::ViewState),
        0,
        "a pending folder is not listed"
    );

    let mut h = Harness::new();
    assert_eq!(title(&h), "");

    #[rustfmt::skip]
    const CASES: &[(&str, &str)] = &[
        ("C:\\Projects\\flex-dir", "flex-dir"),
        ("C:\\",                   "C:\\"),
        ("\\\\server\\share",      "share"),
    ];
    for &(path, name) in CASES {
        h.open(path, vec![]);
        assert_eq!(title(&h), name, "{path}");
    }
    assert!(h.view().panes[0].tabs[0].active);
}

/// §1: `C:\Projects\flex-dir` is drawn as the cells `C:` · `Projects` · `flex-dir`, each
/// carrying the path a click opens.
#[test]
fn s03_1_address_cells() {
    let mut h = Harness::new();
    assert!(h.view().panes[0].address.segments.is_empty());
    h.open("C:\\Projects\\flex-dir", vec![]);
    let address = h.view().panes[0].address.clone();
    assert_eq!(address.text, "C:\\Projects\\flex-dir");
    assert!(!address.editing);
    let cells: Vec<(&str, &str, bool)> = address
        .segments
        .iter()
        .map(|(label, path, first)| (label.as_str(), path.as_str(), *first))
        .collect();
    assert_eq!(
        cells,
        [
            ("C:", "C:\\", true),
            ("Projects", "C:\\Projects", false),
            ("flex-dir", "C:\\Projects\\flex-dir", false),
        ]
    );
}
