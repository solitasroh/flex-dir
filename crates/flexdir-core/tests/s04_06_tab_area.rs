//! Spec 04 §6.5, §3.3, 05 뷰별 배치 수치: the item area is the pane's. A tab that comes in
//! front draws in the size the area has now, also when it was never in front or was behind
//! while the size changed; the screen reports a size only when it changes.
use flexdir_core::command::Command;
use flexdir_core::msg::{Input, Target};
use flexdir_core::persist::{GlobalViewState, PaneRecord, TabRecord, DEFAULT_COLUMNS};
use flexdir_core::settings::Settings;
use flexdir_core::state::TabId;
use flexdir_core::testing::{file, loc, Harness};
use flexdir_core::viewmode::{ViewMode, Viewport};

fn tab_ids(h: &Harness) -> Vec<TabId> {
    h.view().panes[0].tabs.iter().map(|t| t.id).collect()
}

fn files(n: usize) -> Vec<std::sync::Arc<flexdir_core::item::Entry>> {
    (0..n).map(|i| file(&format!("f{i:02}"), 1)).collect()
}

/// How many cells stand in the first line.
fn first_line(h: &Harness) -> usize {
    let cells = h.area().cells;
    cells.iter().filter(|c| c.rect.y == cells[0].rect.y).count()
}

#[test]
fn s04_3_3_a_restored_background_tab_draws_when_it_comes_in_front() {
    let tab = |path: &str| TabRecord {
        folder: loc(path),
        pinned: false,
        title: None,
    };
    let saved = GlobalViewState {
        panes: Some(vec![PaneRecord {
            tabs: vec![tab("C:\\a"), tab("C:\\b")],
            active: 0,
            columns: DEFAULT_COLUMNS,
        }]),
        ..GlobalViewState::default()
    };
    let mut h = Harness::restored(Some(saved), Settings::default());
    h.serve(files(3));
    let behind = tab_ids(&h)[1];
    h.command(Command::ActivateTab, Target::Tab(behind));
    h.finish_switch(files(5));
    assert_eq!(h.names().len(), 5);
}

#[test]
fn s04_6_5_a_tab_behind_while_the_area_grew_fills_the_new_width() {
    let mut h = Harness::new();
    h.open("C:\\a", files(40));
    h.command(Command::ViewAs(ViewMode::LargeIcons), Target::Active);
    let narrow = first_line(&h);
    let first = h.active_tab();

    h.command(Command::NewTab, Target::Active);
    h.finish_switch(Vec::new());
    let tab = h.active_tab();
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (1_600.0, 9_600.0),
            offset: (0.0, 0.0),
        },
    });
    h.command(Command::ActivateTab, Target::Tab(first));
    assert_eq!(first_line(&h), narrow * 2);
}

/// Closing the tab in front brings its neighbour in front the same way.
#[test]
fn s04_6_6_the_neighbour_of_a_closed_tab_draws_in_the_area_as_it_is() {
    let mut h = Harness::new();
    h.open("C:\\a", files(40));
    h.command(Command::ViewAs(ViewMode::LargeIcons), Target::Active);
    let narrow = first_line(&h);

    h.command(Command::NewTab, Target::Active);
    h.finish_switch(Vec::new());
    let tab = h.active_tab();
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (1_600.0, 9_600.0),
            offset: (0.0, 0.0),
        },
    });
    h.command(Command::CloseTab, Target::Tab(tab));
    assert_eq!(first_line(&h), narrow * 2);
}
