//! Whatever command arrives in whatever state, the reducer does not panic. Every variant of
//! `Command`, on every kind of target, in a handful of states a window is ordinarily in, and
//! every raw input the bridge can forward.
use flexdir_core::command::{Chord, Command, Extend, Mods, Vk, Zone, KEYMAP};
use flexdir_core::effect::{Job, Reply, StoreRead};
use flexdir_core::msg::{
    Axis, Button, DropEffect, DropPoint, Input, Life, PointerEv, Target, TimerId,
};
use flexdir_core::persist::{GlobalViewState, PaneRecord, TabRecord, DEFAULT_COLUMNS};
use flexdir_core::settings::Settings;
use flexdir_core::sort::SortKey;
use flexdir_core::state::{NodeId, PaneId, SidePanel, TabId};
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::viewmode::{Move, Point, ViewMode, Viewport};

const MOVES: [Move; 8] = [
    Move::Up,
    Move::Down,
    Move::Left,
    Move::Right,
    Move::Home,
    Move::End,
    Move::PageUp,
    Move::PageDown,
];
const KEYS: [SortKey; 4] = [
    SortKey::Name,
    SortKey::Size,
    SortKey::Type,
    SortKey::Modified,
];
const MODES: [ViewMode; 4] = [
    ViewMode::Details,
    ViewMode::List,
    ViewMode::Tiles,
    ViewMode::LargeIcons,
];

/// One of each variant, and every value of the small parameters. The match has no wildcard:
/// a new variant does not compile until it is listed here.
fn every_command() -> Vec<Command> {
    use Command as C;
    let mut all = Vec::new();
    let seed = [
        C::GoBack,
        C::GoForward,
        C::GoUp,
        C::Refresh,
        C::EditAddress,
        C::EndAddressEdit,
        C::OpenKnownFolder(0),
        C::OpenCrumb(0),
        C::MoveFocus(Move::Up, Extend::Move),
        C::ToggleFocused,
        C::OpenFocused,
        C::SelectAll,
        C::Copy,
        C::Cut,
        C::Paste,
        C::Delete,
        C::DeleteForGood,
        C::BeginRename,
        C::CancelRename,
        C::NewFolder,
        C::SortBy(SortKey::Name),
        C::ViewAs(ViewMode::Details),
        C::GroupBy(None),
        C::OpenInEditor,
        C::OpenInTerminal,
        C::NextPane,
        C::CopyToOther,
        C::MoveToOther,
        C::OpenOther,
        C::ActivateTab,
        C::NewTab,
        C::CloseTab,
        C::CloseOtherTabs,
        C::CloseTabsToRight,
        C::NextTab,
        C::PrevTab,
        C::ReopenTab,
        C::DuplicateTab,
        C::TogglePin,
        C::RenameTab,
        C::CancelTitleEdit,
        C::SendTab,
        C::SetSplit(1),
        C::SplitOnce,
        C::ClosePane,
        C::ToggleTree,
        C::ShowPanel(SidePanel::Tree),
        C::PinCurrentFolder,
        C::OpenSettings,
        C::CollapseTree,
        C::Minimize,
        C::ToggleMaximize,
        C::CloseWindow,
        C::FavPin,
        C::FavRename,
        C::FavCancelRename,
        C::FavUp,
        C::FavDown,
        C::FavUnpin,
        C::CloseSettings,
        C::CheckUpdate,
        C::OpenStateFolder,
        C::UseCurrentFolderAsStart,
        C::TestTerminal,
        C::InstallUpdate,
        C::DismissUpdate,
        C::DismissCrash,
        C::OpenWindow,
        C::Quit,
        C::Swallow,
        C::FocusSearch,
        C::StopSearch,
        C::LeaveSearch,
        C::SortByLocation,
    ];
    for cmd in seed {
        match cmd {
            C::OpenKnownFolder(_) => all.extend([0, 1, 200].map(C::OpenKnownFolder)),
            C::OpenCrumb(_) => all.extend([0, 1, 200].map(C::OpenCrumb)),
            C::MoveFocus(..) => {
                for m in MOVES {
                    for e in [Extend::Move, Extend::Range, Extend::FocusOnly] {
                        all.push(C::MoveFocus(m, e));
                    }
                }
            }
            C::SortBy(_) => all.extend(KEYS.map(C::SortBy)),
            C::ViewAs(_) => all.extend(MODES.map(C::ViewAs)),
            C::GroupBy(_) => {
                all.push(C::GroupBy(None));
                all.extend(KEYS.map(|k| C::GroupBy(Some(k))));
            }
            C::SetSplit(_) => all.extend([0, 1, 2, 3, 4, 5, 255].map(C::SetSplit)),
            C::ShowPanel(_) => {
                all.extend([SidePanel::Tree, SidePanel::Favorites].map(C::ShowPanel))
            }
            C::GoBack
            | C::GoForward
            | C::GoUp
            | C::Refresh
            | C::EditAddress
            | C::EndAddressEdit
            | C::ToggleFocused
            | C::OpenFocused
            | C::SelectAll
            | C::Copy
            | C::Cut
            | C::Paste
            | C::Delete
            | C::DeleteForGood
            | C::BeginRename
            | C::CancelRename
            | C::NewFolder
            | C::OpenInEditor
            | C::OpenInTerminal
            | C::NextPane
            | C::CopyToOther
            | C::MoveToOther
            | C::OpenOther
            | C::ActivateTab
            | C::NewTab
            | C::CloseTab
            | C::CloseOtherTabs
            | C::CloseTabsToRight
            | C::NextTab
            | C::PrevTab
            | C::ReopenTab
            | C::DuplicateTab
            | C::TogglePin
            | C::RenameTab
            | C::CancelTitleEdit
            | C::SendTab
            | C::SplitOnce
            | C::ClosePane
            | C::ToggleTree
            | C::PinCurrentFolder
            | C::OpenSettings
            | C::CollapseTree
            | C::Minimize
            | C::ToggleMaximize
            | C::CloseWindow
            | C::FavPin
            | C::FavRename
            | C::FavCancelRename
            | C::FavUp
            | C::FavDown
            | C::FavUnpin
            | C::CloseSettings
            | C::CheckUpdate
            | C::OpenStateFolder
            | C::UseCurrentFolderAsStart
            | C::TestTerminal
            | C::InstallUpdate
            | C::DismissUpdate
            | C::DismissCrash
            | C::OpenWindow
            | C::Quit
            | C::Swallow
            | C::FocusSearch
            | C::StopSearch
            | C::LeaveSearch
            | C::SortByLocation => all.push(cmd),
        }
    }
    all
}

type Build = fn() -> Harness;

fn listing() -> Vec<std::sync::Arc<flexdir_core::item::Entry>> {
    vec![dir("sub"), file("a.txt", 10), file("b.png", 20_000)]
}

/// Answers whatever the start left asked: tree roots, favorites, tools, the update check.
fn answer_start(h: &mut Harness) {
    let fx = h.take_effects();
    for (key, job) in fx.jobs() {
        let reply = match job {
            Job::Drives => Reply::Drives(vec![flexdir_core::effect::Drive {
                root: loc("C:\\"),
                label: "로컬 디스크 (C:)".into(),
                server: None,
            }]),
            Job::NetworkPlaces => Reply::Places(vec![("NAS".into(), loc("\\\\nas\\share"))]),
            Job::WslDistros => {
                Reply::Places(vec![("Ubuntu".into(), loc("\\\\wsl.localhost\\Ubuntu"))])
            }
            Job::LoadFavorites => Reply::Favorites(StoreRead::Ok(vec![
                (loc("C:\\work"), "work".into()),
                (loc("D:\\"), "D".into()),
            ])),
            Job::DetectTools { .. } => Reply::Tools {
                editor: Some("C:\\Code.exe".into()),
                terminal: Some("C:\\wt.exe".into()),
            },
            Job::UpdateCheck => Reply::Text(Some("9.9.9".into())),
            Job::UpdateDownload(_) => Reply::End(Ok(())),
            _ => continue,
        };
        h.reply(key, reply);
    }
}

fn restored_panes(count: u8) -> Harness {
    let tab = |path: &str, pinned: bool| TabRecord {
        folder: loc(path),
        pinned,
        title: None,
    };
    let pane = |tabs: Vec<TabRecord>| PaneRecord {
        active: tabs.len() - 1,
        tabs,
        columns: DEFAULT_COLUMNS,
    };
    let saved = GlobalViewState {
        panes: Some(vec![
            pane(vec![
                tab("C:\\a", true),
                tab("C:\\b", false),
                tab("C:\\c", false),
            ]),
            pane(vec![tab("\\\\server", false), tab("D:\\", false)]),
            pane(vec![tab("C:\\third", false)]),
        ]),
        pane_count: count,
        ..GlobalViewState::default()
    };
    let mut h = Harness::restored(Some(saved), Settings::default());
    answer_start(&mut h);
    answer_start(&mut h);
    h
}

/// The states a window is ordinarily in when a command arrives.
const STATES: &[(&str, Build)] = &[
    ("assembled, nothing read", Harness::new),
    ("restoring, no reply yet", || {
        let mut h = Harness::new();
        h.life(Life::Activate { args: Vec::new() });
        h
    }),
    ("started, the first folder still listing", || {
        Harness::restored(None, Settings::default())
    }),
    ("one pane, a folder listed, a selection", || {
        let mut h = Harness::restored(None, Settings::default());
        answer_start(&mut h);
        answer_start(&mut h);
        h.serve(listing());
        h.select(&["a.txt", "b.png"]);
        h
    }),
    ("one pane, grouped, a rename open", || {
        let mut h = Harness::new();
        h.open("C:\\grouped", listing());
        h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
        h.settle();
        h.select(&["a.txt"]);
        h.command(Command::BeginRename, Target::Active);
        h
    }),
    ("one pane, an empty folder", || {
        let mut h = Harness::new();
        h.open("C:\\empty", vec![]);
        h
    }),
    ("three tabs, one pinned, the others not opened", || {
        restored_panes(1)
    }),
    ("two panes, a folded third", || {
        let mut h = restored_panes(2);
        h.serve(listing());
        h.select(&["sub"]);
        h
    }),
    ("four panes, settings open, both bars up", || {
        let mut h = restored_panes(4);
        h.command(Command::OpenSettings, Target::Active);
        h.life(Life::Panicked {
            what: "earlier".into(),
        });
        h
    }),
    ("tree open with children, a favorite being renamed", || {
        let mut h = restored_panes(2);
        for row in h.view().tree.rows {
            h.input(Input::TreeExpand {
                node: row.node,
                expanded: true,
            });
        }
        answer_tree(&mut h);
        let favorite = h.view().favorites.first().map(|r| r.node);
        if let Some(node) = favorite {
            h.command(Command::FavRename, Target::Node(node));
        }
        h
    }),
];

fn answer_tree(h: &mut Harness) {
    let fx = h.take_effects();
    for (key, job) in fx.jobs() {
        if let Job::TreeChildren { folder, .. } = job {
            let child = folder.child(&"kid".encode_utf16().collect::<Vec<u16>>());
            let kids = child.ok().map(|at| ("kid".to_string(), at));
            h.reply(key, Reply::Places(kids.into_iter().collect()));
        }
    }
}

/// Every target a command can arrive with: the real ones of this window and ones that name
/// nothing (a tab closed meanwhile, a node replaced).
fn targets(h: &Harness) -> Vec<Target> {
    let view = h.view();
    let mut all = vec![
        Target::Active,
        Target::Pane(PaneId(9_999)),
        Target::Tab(TabId(9_999)),
        Target::Node(NodeId(9_999)),
    ];
    for pane in &view.panes {
        all.push(Target::Pane(pane.id));
        all.extend(pane.tabs.iter().map(|t| Target::Tab(t.id)));
    }
    all.extend(view.tree.rows.iter().map(|r| Target::Node(r.node)));
    all
}

#[test]
fn s05_no_command_panics_in_any_state() {
    let commands = every_command();
    let mut runs = 0;
    for (state, build) in STATES {
        let count = targets(&build()).len();
        for cmd in &commands {
            for at in 0..count {
                let mut h = build();
                let target = targets(&h)[at];
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    h.command(*cmd, target);
                    // What the command left must still project, and take a second press.
                    h.view();
                    h.command(*cmd, target);
                    h.view();
                }));
                assert!(ran.is_ok(), "{cmd:?} on {target:?} in state: {state}");
                runs += 1;
            }
        }
    }
    assert!(runs > 5_000, "{runs} runs");
}

/// Every key the map knows, in every zone, and every other input with ids that exist and
/// ids that do not.
#[test]
fn s05_no_input_panics_in_any_state() {
    for (state, build) in STATES {
        let probe = build();
        let view = probe.view();
        let pane_ids: Vec<PaneId> = view.panes.iter().map(|p| p.id).collect();
        let tab_ids: Vec<TabId> = view
            .panes
            .iter()
            .flat_map(|p| &p.tabs)
            .map(|t| t.id)
            .collect();
        let node_ids: Vec<NodeId> = view.tree.rows.iter().map(|r| r.node).collect();
        let panes = [
            pane_ids.first().copied(),
            pane_ids.last().copied(),
            Some(PaneId(9_999)),
        ];
        let tabs = [
            tab_ids.first().copied(),
            tab_ids.last().copied(),
            Some(TabId(9_999)),
        ];
        let nodes = [
            node_ids.first().copied(),
            node_ids.last().copied(),
            Some(NodeId(9_999)),
        ];

        let mut inputs: Vec<Box<dyn Fn() -> Input>> = Vec::new();
        for row in KEYMAP {
            for &zone in row.zones {
                for pane in [None, panes[0], panes[2]] {
                    for mods in [
                        Mods::default(),
                        Mods {
                            ctrl: true,
                            shift: true,
                            alt: true,
                        },
                    ] {
                        let vk = row.key;
                        inputs.push(Box::new(move || Input::Key {
                            zone,
                            in_pane: pane,
                            chord: Chord { vk, mods },
                            text: Some('a'),
                        }));
                    }
                }
            }
        }
        for zone in [Zone::List, Zone::Tree, Zone::Settings, Zone::Window] {
            inputs.push(Box::new(move || Input::Key {
                zone,
                in_pane: None,
                chord: Chord {
                    vk: Vk(0),
                    mods: Mods::default(),
                },
                text: Some('가'),
            }));
        }
        for pane in panes.into_iter().flatten() {
            inputs.push(Box::new(move || Input::NavButton {
                pane: Some(pane),
                forward: true,
            }));
            inputs.push(Box::new(move || Input::ToolbarWidth { pane, width: 0.0 }));
            for width in [f32::NAN, -5.0, 0.0, 40.0, 1e9, f32::INFINITY] {
                inputs.push(Box::new(move || Input::TabStripWidth { pane, width }));
                for column in [0, 3, 4, 255] {
                    inputs.push(Box::new(move || Input::ColumnDrag {
                        pane,
                        column,
                        width,
                    }));
                    inputs.push(Box::new(move || Input::ColumnAutofit {
                        pane,
                        column,
                        measured: vec![width, 12.0],
                    }));
                }
            }
            for delta in [i32::MIN, -120, 0, 119, 120, i32::MAX] {
                inputs.push(Box::new(move || Input::TabStripWheel { pane, delta }));
            }
            for tab in tabs.into_iter().flatten() {
                for gap in [None, Some(0), Some(1), Some(99)] {
                    inputs.push(Box::new(move || Input::TabDrop {
                        tab,
                        onto: pane,
                        gap,
                    }));
                }
            }
            inputs.push(Box::new(move || Input::FilesDropped {
                paths: vec!["C:\\x".encode_utf16().collect(), Vec::new()],
                at: DropPoint::TabStrip(pane),
                effect: DropEffect::Move,
            }));
        }
        for tab in tabs.into_iter().flatten() {
            let at = Point { x: 5.0, y: 30.0 };
            for button in [Button::Left, Button::Right, Button::Middle, Button::Back] {
                inputs.push(Box::new(move || Input::Pointer {
                    tab,
                    ev: PointerEv::Down {
                        at,
                        button,
                        mods: Mods::default(),
                        list_had_focus: false,
                    },
                }));
                inputs.push(Box::new(move || Input::Pointer {
                    tab,
                    ev: PointerEv::Up {
                        at,
                        button,
                        mods: Mods::default(),
                        screen: (0, 0),
                    },
                }));
            }
            inputs.push(Box::new(move || Input::Pointer {
                tab,
                ev: PointerEv::Move {
                    at: Point { x: 500.0, y: 500.0 },
                    left_down: true,
                    mods: Mods::default(),
                },
            }));
            inputs.push(Box::new(move || Input::Pointer {
                tab,
                ev: PointerEv::CaptureLost,
            }));
            for size in [(0.0, 0.0), (800.0, 600.0), (f32::NAN, 10.0), (1.0, 1.0)] {
                inputs.push(Box::new(move || Input::Viewport {
                    tab,
                    viewport: Viewport {
                        size,
                        offset: (0.0, 1e7),
                    },
                }));
            }
            for text in ["", "C:\\x", "??", "\\\\"] {
                inputs.push(Box::new(move || Input::AddressEdit {
                    tab,
                    text: text.into(),
                }));
                inputs.push(Box::new(move || Input::AddressSubmit {
                    tab,
                    text: text.into(),
                }));
                inputs.push(Box::new(move || Input::RenameCommit {
                    tab,
                    text: text.into(),
                }));
                inputs.push(Box::new(move || Input::TitleCommit {
                    tab,
                    text: text.into(),
                }));
            }
            inputs.push(Box::new(move || Input::AddressBlur { tab }));
            inputs.push(Box::new(move || Input::RenameFocusLost { tab }));
            inputs.push(Box::new(move || Input::FilesDropped {
                paths: vec!["C:\\x".encode_utf16().collect()],
                at: DropPoint::Item { tab, at },
                effect: DropEffect::Copy,
            }));
        }
        for node in nodes.into_iter().flatten() {
            inputs.push(Box::new(move || Input::TreeSelect(node)));
            for expanded in [true, false] {
                inputs.push(Box::new(move || Input::TreeExpand { node, expanded }));
            }
            inputs.push(Box::new(move || Input::FavLabelCommit {
                node,
                text: "새 이름".into(),
            }));
        }
        for width in [f32::NAN, 0.0, 300.0, 1e9] {
            inputs.push(Box::new(move || Input::TreeWidth(width)));
            for axis in [Axis::Columns, Axis::Rows] {
                inputs.push(Box::new(move || Input::SplitterDragEnd {
                    axis,
                    before: width,
                    after: 0.0,
                }));
            }
            inputs.push(Box::new(move || Input::WindowPlacement {
                x: width,
                y: width,
                w: width,
                h: width,
                maximized: true,
                minimized: false,
            }));
        }
        for key in [
            "theme",
            "startMode",
            "startFolder",
            "terminalPreset",
            "showHiddenItems",
            "nope",
        ] {
            for value in ["Dark", "Fixed", "Custom", "7", ""] {
                inputs.push(Box::new(move || Input::SettingPick { key, value }));
                inputs.push(Box::new(move || Input::SettingText {
                    key,
                    text: value.into(),
                }));
            }
            inputs.push(Box::new(move || Input::SettingCheck { key, checked: true }));
        }
        inputs.push(Box::new(|| Input::FilesDropped {
            paths: vec![
                "C:\\x".encode_utf16().collect(),
                "x".encode_utf16().collect(),
            ],
            at: DropPoint::Tree,
            effect: DropEffect::Link,
        }));

        for (at, input) in inputs.iter().enumerate() {
            let mut h = build();
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                h.input(input());
                h.view();
                h.input(input());
                h.fire(TimerId::RenameClick(TabId(2), 1));
                h.fire(TimerId::Backoff(TabId(9_999), 1));
                for life in [
                    Life::WindowShown,
                    Life::WindowDeactivated,
                    Life::SystemThemeChanged,
                    Life::CloseRequested,
                    Life::SessionEnding,
                    Life::Quit,
                ] {
                    h.life(life);
                }
                h.view();
            }));
            assert!(ran.is_ok(), "input #{at} in state: {state}");
        }
    }
}
