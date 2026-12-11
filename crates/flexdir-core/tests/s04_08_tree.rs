//! Spec 04 §8: the folder tree and its favorites; 05 즐겨찾기로 끌어 놓기.
use flexdir_core::command::{Command, MenuId, Mods, Vk, Zone};
use flexdir_core::effect::{CancelKey, Drive, Failure, Job, Reply, Slot, StoreRead};
use flexdir_core::item::FolderChange;
use flexdir_core::location::Location;
use flexdir_core::msg::{Axis, DropEffect, DropPoint, Input, Target};
use flexdir_core::settings::Settings;
use flexdir_core::state::{NodeId, SidePanel};
use flexdir_core::testing::{loc, Harness};
use flexdir_core::text::WStr;
use flexdir_core::view::TreeRowView;

fn drive(root: &str, label: &str, server: Option<&str>) -> Drive {
    Drive {
        root: loc(root),
        label: label.into(),
        server: server.map(loc),
    }
}

fn place(label: &str, at: &str) -> (String, Location) {
    (label.to_string(), loc(at))
}

fn asked(h: &mut Harness, is: fn(&Job) -> bool) -> Option<CancelKey> {
    h.take_effects().key_of(is)
}

/// A started window whose tree was answered: these drives and favorites, no network places
/// and no WSL distributions.
fn tree(drives: Vec<Drive>, favorites: &[(&str, &str)]) -> Harness {
    let mut h = Harness::restored(None, Settings::default());
    let fx = h.take_effects();
    let key = |is: fn(&Job) -> bool| fx.key_of(is).expect("the start asks for it");
    h.reply(key(|j| matches!(j, Job::Drives)), Reply::Drives(drives));
    h.reply(
        key(|j| matches!(j, Job::NetworkPlaces)),
        Reply::Places(vec![]),
    );
    h.reply(key(|j| matches!(j, Job::WslDistros)), Reply::Places(vec![]));
    let list = favorites
        .iter()
        .map(|(at, label)| (loc(at), label.to_string()));
    let favorites = Reply::Favorites(StoreRead::Ok(list.collect()));
    h.reply(key(|j| matches!(j, Job::LoadFavorites)), favorites);
    h.serve(vec![]);
    h.take_effects();
    h
}

fn c_drive() -> Vec<Drive> {
    vec![drive("C:\\", "로컬 디스크 (C:)", None)]
}

fn rows(h: &Harness) -> Vec<TreeRowView> {
    h.view().tree.rows
}

/// (depth, label) of every row.
fn shape(h: &Harness) -> Vec<(u16, String)> {
    rows(h).into_iter().map(|r| (r.depth, r.label)).collect()
}

fn node(h: &Harness, label: &str) -> NodeId {
    let found = rows(h).into_iter().find(|r| r.label == label);
    found.unwrap_or_else(|| panic!("no row {label}")).node
}

fn expand(h: &mut Harness, label: &str, expanded: bool) {
    let node = node(h, label);
    h.input(Input::TreeExpand { node, expanded });
}

/// Opens the row and answers its children with these folder names, in this order.
fn expand_with(h: &mut Harness, label: &str, parent: &str, children: &[&str]) {
    expand(h, label, true);
    let key = asked(h, |j| matches!(j, Job::TreeChildren { .. })).expect("children are asked");
    answer_children(h, key, parent, children);
}

fn answer_children(h: &mut Harness, key: CancelKey, parent: &str, children: &[&str]) {
    let parent = parent.trim_end_matches('\\');
    let found = children.iter().map(|c| place(c, &format!("{parent}\\{c}")));
    h.reply(key, Reply::Places(found.collect()));
}

fn favorite_labels(h: &Harness) -> Vec<String> {
    h.view().favorites.into_iter().map(|r| r.label).collect()
}

fn saved_favorites(h: &mut Harness) -> Vec<Vec<(Location, String)>> {
    let fx = h.take_effects();
    let saves = fx.jobs().into_iter().filter_map(|(_, job)| match job {
        Job::SaveFavorites(list) => Some(list.clone()),
        _ => None,
    });
    saves.collect()
}

/// §8.2: under the favorites group stand `내 PC` (network places as named, then drives in
/// their order), `네트워크` (the servers of mapped drives, each once, in first-seen order) and
/// `Linux` (the WSL distributions). `내 PC` starts open and always stands; the other two start
/// folded and stand only when they hold something.
#[test]
fn s04_8_2_roots() {
    let mut h = Harness::restored(None, Settings::default());
    let fx = h.take_effects();
    let key = |is: fn(&Job) -> bool| fx.key_of(is).expect("the start asks for it");
    h.reply(
        key(|j| matches!(j, Job::NetworkPlaces)),
        Reply::Places(vec![place("NAS 자료", "\\\\nas\\data\\deep\\folder")]),
    );
    h.reply(
        key(|j| matches!(j, Job::WslDistros)),
        Reply::Places(vec![place(
            "Ubuntu-26.04",
            "\\\\wsl.localhost\\Ubuntu-26.04",
        )]),
    );
    assert_eq!(shape(&h).len(), 2, "the roots stand when every list is in");
    h.reply(
        key(|j| matches!(j, Job::Drives)),
        Reply::Drives(vec![
            drive("C:\\", "로컬 디스크 (C:)", None),
            drive("Y:\\", "공유 (Y:)", Some("\\\\10.10.10.23")),
            drive("Z:\\", "자료 (Z:)", Some("\\\\files")),
            drive("X:\\", "다른 공유 (X:)", Some("\\\\10.10.10.23")),
        ]),
    );
    expand(&mut h, "네트워크", true);
    expand(&mut h, "Linux", true);
    assert!(
        h.take_effects().is_empty(),
        "a group is no folder: nothing is read"
    );
    let shown: Vec<(u16, String, char, bool, bool)> = rows(&h)
        .into_iter()
        .map(|r| (r.depth, r.label, r.glyph, r.bold, r.expandable))
        .collect();
    let group = |label: &str, glyph: char| (0, label.to_string(), glyph, true, true);
    let row = |label: &str, glyph: char| (1, label.to_string(), glyph, false, true);
    assert_eq!(
        shown,
        [
            (0, "즐겨찾기".to_string(), '\u{E735}', true, false),
            group("내 PC", '\u{E7F4}'),
            row("NAS 자료", '\u{E704}'),
            row("로컬 디스크 (C:)", '\u{E8B7}'),
            row("공유 (Y:)", '\u{E704}'),
            row("자료 (Z:)", '\u{E704}'),
            row("다른 공유 (X:)", '\u{E704}'),
            group("네트워크", '\u{E968}'),
            row("\\\\10.10.10.23", '\u{E968}'),
            row("\\\\files", '\u{E968}'),
            group("Linux", '\u{E756}'),
            row("Ubuntu-26.04", '\u{E704}'),
        ]
    );

    // No drive at all is a `내 PC` without an arrow, not an error; a list that failed is
    // empty, and an empty `네트워크` or `Linux` does not stand.
    let mut h = Harness::restored(None, Settings::default());
    let fx = h.take_effects();
    let key = |is: fn(&Job) -> bool| fx.key_of(is).expect("the start asks for it");
    h.reply(key(|j| matches!(j, Job::Drives)), Reply::Drives(vec![]));
    let failed = || Reply::End(Err(Failure::Other("net".into())));
    h.reply(key(|j| matches!(j, Job::NetworkPlaces)), failed());
    h.reply(key(|j| matches!(j, Job::WslDistros)), failed());
    assert_eq!(
        shape(&h),
        [(0, "즐겨찾기".to_string()), (0, "내 PC".to_string())]
    );
    assert!(!rows(&h)[1].expandable);
}

/// §8.2: a group row goes nowhere when pressed and has no menu; it folds and opens like a
/// node, and `모두 접기` folds it too.
#[test]
fn s04_8_2_a_group_is_no_folder() {
    let mut h = tree(c_drive(), &[]);
    let this_pc = node(&h, "내 PC");
    h.input(Input::TreeSelect(this_pc));
    assert!(h.take_effects().is_empty(), "no pane goes anywhere");
    assert!(rows(&h)[1].selected);
    assert!(h.menu(MenuId::TreeNode, Target::Node(this_pc)).is_empty());
    h.command(Command::FavPin, Target::Node(this_pc));
    assert!(favorite_labels(&h).is_empty(), "nothing to pin");

    expand(&mut h, "내 PC", false);
    assert_eq!(
        shape(&h),
        [(0, "즐겨찾기".to_string()), (0, "내 PC".to_string())]
    );
    expand(&mut h, "내 PC", true);
    h.command(Command::CollapseTree, Target::Active);
    assert!(!rows(&h)[1].expanded, "모두 접기 folds the groups too");
}

/// §8.3: children are asked when a node first opens, once; folders only come back, shown in
/// natural order. A folder without folders, or one that cannot be read, loses its arrow.
#[test]
fn s04_8_3_lazy_expansion() {
    let mut h = tree(c_drive(), &[]);
    expand(&mut h, "로컬 디스크 (C:)", true);
    let fx = h.take_effects();
    let key = fx.key_of(|j| matches!(j, Job::TreeChildren { .. }));
    assert!(matches!(
        fx.jobs()[..],
        [(_, Job::TreeChildren { folder, show_hidden: false })] if *folder == loc("C:\\")
    ));
    answer_children(&mut h, key.unwrap(), "C:\\", &["step10", "step2", "Step1"]);
    assert_eq!(
        shape(&h)[2..],
        [
            (1, "로컬 디스크 (C:)".to_string()),
            (2, "Step1".to_string()),
            (2, "step2".to_string()),
            (2, "step10".to_string()),
        ]
    );

    expand(&mut h, "로컬 디스크 (C:)", false);
    assert_eq!(shape(&h).len(), 3);
    expand(&mut h, "로컬 디스크 (C:)", true);
    assert!(h.take_effects().is_empty(), "read once, never again");
    assert_eq!(shape(&h).len(), 6);

    expand_with(&mut h, "Step1", "C:\\Step1", &[]);
    let empty = rows(&h).into_iter().find(|r| r.label == "Step1").unwrap();
    assert!(!empty.expandable, "read and found without folders");

    expand(&mut h, "step2", true);
    let key = asked(&mut h, |j| matches!(j, Job::TreeChildren { .. })).unwrap();
    h.reply(key, Reply::End(Err(Failure::Other("denied".into()))));
    let failed = rows(&h).into_iter().find(|r| r.label == "step2").unwrap();
    assert!(!failed.expandable);
    assert!(
        rows(&h)
            .into_iter()
            .find(|r| r.label == "step10")
            .unwrap()
            .expandable
    );
}

/// §8.3 (E-8): a folder the tree has read is read again when the watch of a pane showing it
/// says a name was added, removed or renamed there, so a deleted folder leaves the tree at
/// once. A change of contents alone reads nothing.
#[test]
fn s04_8_3_a_change_in_a_shown_folder_rereads_its_node() {
    let mut h = tree(c_drive(), &[]);
    expand_with(&mut h, "로컬 디스크 (C:)", "C:\\", &["Temp", "Users"]);
    h.open("C:\\", vec![]);
    h.take_effects();
    let reads = |h: &mut Harness| {
        let fx = h.take_effects();
        let found = fx.jobs().into_iter().filter_map(|(key, j)| match j {
            Job::TreeChildren { folder, .. } => Some((key, folder.display().to_display())),
            _ => None,
        });
        found.collect::<Vec<_>>()
    };

    h.change(vec![FolderChange::Changed(WStr::from("Users"))], vec![]);
    assert!(reads(&mut h).is_empty(), "a changed name reads nothing");

    h.change(vec![FolderChange::Removed(WStr::from("Temp"))], vec![]);
    let asked = reads(&mut h);
    assert_eq!(
        asked.iter().map(|a| a.1.as_str()).collect::<Vec<_>>(),
        ["C:\\"],
        "the node of the folder is read again"
    );
    answer_children(&mut h, asked[0].0, "C:\\", &["Users"]);
    assert_eq!(
        shape(&h)[2..],
        [
            (1, "로컬 디스크 (C:)".to_string()),
            (2, "Users".to_string())
        ]
    );
}

/// §8.3: what is under a mapped drive is a network node too.
#[test]
fn s04_8_3_network_is_inherited() {
    let mut h = tree(vec![drive("Z:\\", "자료 (Z:)", Some("\\\\files"))], &[]);
    expand_with(&mut h, "자료 (Z:)", "Z:\\", &["team"]);
    let child = rows(&h).into_iter().find(|r| r.label == "team").unwrap();
    assert_eq!(child.glyph, '\u{E704}');
}

/// §8.4: a node that becomes selected sends the active tab there, and so does pressing it
/// again; the tree does not follow the pane; the favorites group goes nowhere.
#[test]
fn s04_8_4_selecting_a_node_navigates() {
    let mut h = tree(c_drive(), &[("C:\\work", "work")]);
    let tab = h.active_tab();
    let c = node(&h, "로컬 디스크 (C:)");
    h.input(Input::TreeSelect(c));
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\")));
    h.serve(vec![]);
    h.open("C:\\elsewhere", vec![]);
    assert!(rows(&h)[2].selected, "the tree keeps its selection");
    h.take_effects();

    h.input(Input::TreeSelect(c));
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\")),
        "the selected node again goes back there"
    );
    h.serve(vec![]);
    h.take_effects();

    let group = node(&h, "즐겨찾기");
    h.input(Input::TreeSelect(group));
    assert!(h.take_effects().is_empty());
    assert!(rows(&h)[0].selected);

    h.input(Input::TreeSelect(c));
    assert_eq!(
        h.take_effects().count(tab, Slot::ViewState),
        1,
        "selected anew"
    );
    h.command(Command::GoBack, Target::Active);
    assert_eq!(
        h.take_effects().count(tab, Slot::ViewState),
        1,
        "with history"
    );
}

/// §8.4: after another pane became the active one, pressing the node the tree still has
/// selected sends that pane there.
#[test]
fn s04_8_4_the_selected_node_again_sends_the_pane_now_active() {
    let mut h = tree(c_drive(), &[]);
    let c = node(&h, "로컬 디스크 (C:)");
    h.input(Input::TreeSelect(c));
    h.serve(vec![]);
    h.command(Command::SetSplit(2), Target::Active);
    h.take_effects();
    let right = h.view().panes[1]
        .tabs
        .iter()
        .find(|t| t.active)
        .expect("an active tab")
        .id;
    h.command(Command::ActivateTab, Target::Tab(right));
    h.take_effects();

    h.input(Input::TreeSelect(c));
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(right, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\")),
        "the right pane goes to the node"
    );
}

/// §8.5: `모두 접기` folds every depth and every group, and keeps what was read.
#[test]
fn s04_8_5_collapse_all() {
    let mut h = tree(c_drive(), &[("C:\\work", "work")]);
    expand(&mut h, "즐겨찾기", true);
    expand_with(&mut h, "로컬 디스크 (C:)", "C:\\", &["Users"]);
    expand_with(&mut h, "Users", "C:\\Users", &["me"]);
    assert_eq!(shape(&h).len(), 6);
    h.command(Command::CollapseTree, Target::Active);
    assert_eq!(
        shape(&h),
        [(0, "즐겨찾기".to_string()), (0, "내 PC".to_string())]
    );
    expand(&mut h, "내 PC", true);
    expand(&mut h, "로컬 디스크 (C:)", true);
    expand(&mut h, "Users", true);
    assert!(h.take_effects().is_empty(), "nothing is listed again");
    assert_eq!(shape(&h).len(), 5);
}

/// §8.5 and the side panel: the title bar button folds and unfolds; an activity bar icon
/// shows its panel, and pressed for the panel already showing folds it. Folded, the panel
/// and its splitter take no width.
#[test]
fn s04_8_5_showing_and_hiding_the_side_panel() {
    let mut h = Harness::new();
    let state = |h: &Harness| {
        let view = h.view();
        let checked: Vec<bool> = view.activity.iter().map(|b| b.checked).collect();
        (
            view.side,
            view.side_columns,
            view.title_bar[0].tooltip.clone(),
            checked,
        )
    };
    let open = (220.0, 6.0);
    assert_eq!(
        state(&h),
        (
            Some(SidePanel::Tree),
            open,
            "폴더 트리 접기".into(),
            vec![true, false]
        )
    );
    h.command(Command::ToggleTree, Target::Active);
    assert_eq!(
        state(&h),
        (
            None,
            (0.0, 0.0),
            "폴더 트리 펴기".into(),
            vec![false, false]
        )
    );
    h.command(Command::ShowPanel(SidePanel::Favorites), Target::Active);
    assert_eq!(state(&h).0, Some(SidePanel::Favorites));
    assert_eq!(state(&h).3, [false, true]);
    assert_eq!(
        state(&h).2,
        "폴더 트리 펴기",
        "with the other panel in front the tree icon would open the tree"
    );
    assert!(!h.view().tree.visible, "the other panel is in front");
    h.command(Command::ShowPanel(SidePanel::Tree), Target::Active);
    assert_eq!(state(&h).0, Some(SidePanel::Tree));
    h.command(Command::ShowPanel(SidePanel::Tree), Target::Active);
    assert_eq!(state(&h).0, None, "the icon of the showing panel folds it");
    h.command(Command::ToggleTree, Target::Active);
    assert_eq!(
        state(&h).0,
        Some(SidePanel::Tree),
        "and it comes back as it was"
    );
    assert!(h.saved().tree_visible);
}

/// §8.5: the width is cut to 120..480; NaN is the minimum.
#[test]
fn s04_8_5_tree_width() {
    #[rustfmt::skip]
    const CASES: &[(f32, f32)] = &[
        (300.0,    300.0),
        (120.0,    120.0),
        (480.0,    480.0),
        (50.0,     120.0),
        (0.0,      120.0),
        (900.0,    480.0),
        (f32::NAN, 120.0),
    ];
    for &(dragged, width) in CASES {
        let mut h = Harness::new();
        h.input(Input::TreeWidth(dragged));
        assert_eq!(h.view().tree.width, width, "{dragged}");
        assert_eq!(h.saved().tree_width, f64::from(width), "{dragged}");
    }
}

/// 05 uncertain 13 (B-10): a splitter between panes dragged while the tree is hidden leaves
/// the tree at its minimum width when it shows again.
#[test]
fn s05_a_pane_splitter_drag_measures_the_hidden_tree() {
    let mut h = Harness::new();
    h.input(Input::TreeWidth(300.0));
    let drag = Input::SplitterDragEnd {
        axis: Axis::Columns,
        before: 500.0,
        after: 500.0,
    };
    h.input(drag);
    assert_eq!(h.view().tree.width, 300.0, "a visible tree keeps its width");
    h.command(Command::ToggleTree, Target::Active);
    h.input(Input::SplitterDragEnd {
        axis: Axis::Rows,
        before: 1.0,
        after: 1.0,
    });
    h.command(Command::ToggleTree, Target::Active);
    assert_eq!(h.view().side_columns, (120.0, 6.0));
}

/// §8.6: the star in the title bar pins the active tab's folder, labelled with its name, at
/// the end; a folder already there (in any case) is nothing, not even a save.
#[test]
fn s04_8_6_pinning_the_current_folder() {
    let mut h = tree(c_drive(), &[("C:\\work", "일")]);
    h.command(Command::PinCurrentFolder, Target::Active);
    assert_eq!(
        favorite_labels(&h),
        ["일", "me"],
        "the profile folder the pane shows"
    );
    h.take_effects();
    h.open("C:\\Docs\\Reports", vec![]);
    h.take_effects();
    h.command(Command::PinCurrentFolder, Target::Active);
    assert_eq!(favorite_labels(&h), ["일", "me", "Reports"]);
    assert_eq!(saved_favorites(&mut h).len(), 1);
    h.open("C:\\WORK", vec![]);
    h.take_effects();
    h.command(Command::PinCurrentFolder, Target::Active);
    assert!(saved_favorites(&mut h).is_empty(), "C:\\work is C:\\WORK");

    let mut h = Harness::new();
    h.command(Command::PinCurrentFolder, Target::Active);
    assert!(h.take_effects().is_empty(), "no folder, nothing to pin");
}

/// §8.6: paths dropped on the tree. Only real folders are kept; the file system is asked
/// about everything that is not a root; one save for the whole batch.
#[test]
fn s04_8_6_dropping_paths_on_the_tree() {
    // (dropped paths, which of the asked ones are folders, favorites added)
    #[rustfmt::skip]
    const CASES: &[(&[&str], &[bool], &[&str])] = &[
        (&["C:\\work", "C:\\note.txt"], &[true, false], &["work"]),
        (&["C:\\없는폴더"],              &[false],       &[]),
        (&["", "??"],                   &[],            &[]),
        (&["C:\\a", "C:\\b"],           &[true, true],  &["a", "b"]),
        (&["C:\\old"],                  &[],            &[]),
        // The same folder twice in a batch, and a root, which is a folder without asking.
        (&["C:\\a", "c:\\A", "D:\\"],   &[true],        &["a", "D:\\"]),
    ];
    for &(dropped, folders, added) in CASES {
        let mut h = tree(c_drive(), &[("C:\\old", "old")]);
        h.input(Input::FilesDropped {
            paths: dropped.iter().map(|p| p.encode_utf16().collect()).collect(),
            at: DropPoint::Tree,
            effect: DropEffect::Link,
        });
        let fx = h.take_effects();
        let is_save = |j: &Job| matches!(j, Job::SaveFavorites(_));
        let mut saves = fx.jobs().iter().filter(|(_, j)| is_save(j)).count();
        if let Some(key) = fx.key_of(|j| matches!(j, Job::IsFolder(_))) {
            let asked = fx.jobs().into_iter().find_map(|(_, j)| match j {
                Job::IsFolder(paths) => Some(paths.len()),
                _ => None,
            });
            assert_eq!(asked, Some(folders.len()), "{dropped:?}");
            h.reply(key, Reply::Bools(folders.to_vec()));
            saves += saved_favorites(&mut h).len();
        } else {
            assert!(folders.is_empty(), "{dropped:?}: nothing was asked");
        }
        assert_eq!(favorite_labels(&h)[1..], *added, "{dropped:?}");
        assert_eq!(saves, usize::from(!added.is_empty()), "{dropped:?}");
    }
}

/// §8.6: the label editor. Enter takes the trimmed text and saves; blank keeps the label;
/// Esc or a lost focus cancels; a node that is no favorite has no editor.
#[test]
fn s04_8_6_renaming_a_favorite() {
    // (typed, label after Enter, saved)
    #[rustfmt::skip]
    const CASES: &[(&str, &str, bool)] = &[
        ("프로젝트",     "프로젝트", true),
        ("  프로젝트  ", "프로젝트", true),
        ("   ",         "work",    false),
        ("",            "work",    false),
    ];
    for &(typed, label, saved) in CASES {
        let mut h = tree(c_drive(), &[("C:\\work", "work")]);
        expand(&mut h, "즐겨찾기", true);
        let fav = node(&h, "work");
        h.command(Command::FavRename, Target::Node(fav));
        assert_eq!(rows(&h)[1].editing.as_deref(), Some("work"));
        h.input(Input::FavLabelCommit {
            node: fav,
            text: typed.into(),
        });
        assert_eq!(favorite_labels(&h), [label], "{typed:?}");
        assert!(rows(&h)[1].editing.is_none());
        let saves = saved_favorites(&mut h);
        assert_eq!(saves.len(), usize::from(saved), "{typed:?}");
        if saved {
            assert_eq!(
                saves[0],
                [(loc("C:\\work"), label.to_string())],
                "the path stays"
            );
        }
    }

    let mut h = tree(c_drive(), &[("C:\\work", "work")]);
    expand(&mut h, "즐겨찾기", true);
    let fav = node(&h, "work");
    h.command(Command::FavRename, Target::Node(fav));
    h.key(Zone::FavoriteEditor, Mods::default(), Vk::ESCAPE, None);
    h.key(Zone::FavoriteEditor, Mods::default(), Vk::ESCAPE, None);
    assert!(rows(&h)[1].editing.is_none());
    h.input(Input::FavLabelCommit {
        node: fav,
        text: "late".into(),
    });
    assert_eq!(
        favorite_labels(&h),
        ["work"],
        "a commit with no editor open is nothing"
    );

    let drive = node(&h, "로컬 디스크 (C:)");
    h.command(Command::FavRename, Target::Node(drive));
    assert!(rows(&h).iter().all(|r| r.editing.is_none()));
}

/// §8.6: up, down and remove; nothing happens past either end. The group keeps its state
/// through a change and folds when the last favorite goes.
#[test]
fn s04_8_6_ordering_and_removing_favorites() {
    // (command, on which favorite, order after, saved)
    #[rustfmt::skip]
    const CASES: &[(Command, &str, &[&str], bool)] = &[
        (Command::FavUp,    "b", &["b", "a", "c"], true),
        (Command::FavDown,  "b", &["a", "c", "b"], true),
        (Command::FavUp,    "a", &["a", "b", "c"], false),
        (Command::FavDown,  "c", &["a", "b", "c"], false),
        (Command::FavUnpin, "b", &["a", "c"],      true),
    ];
    for &(cmd, on, order, saved) in CASES {
        let favorites = [("C:\\a", "a"), ("C:\\b", "b"), ("C:\\c", "c")];
        let mut h = tree(c_drive(), &favorites);
        expand(&mut h, "즐겨찾기", true);
        let fav = node(&h, on);
        h.command(cmd, Target::Node(fav));
        assert_eq!(favorite_labels(&h), order, "{cmd:?} {on}");
        assert_eq!(
            saved_favorites(&mut h).len(),
            usize::from(saved),
            "{cmd:?} {on}"
        );
        assert!(rows(&h)[0].expanded, "the group stays open");
    }

    let mut h = tree(c_drive(), &[("C:\\a", "a")]);
    expand(&mut h, "즐겨찾기", true);
    expand_with(&mut h, "로컬 디스크 (C:)", "C:\\", &["Users"]);
    let fav = node(&h, "a");
    h.command(Command::FavUnpin, Target::Node(fav));
    let group = rows(&h)[0].clone();
    assert!(
        !group.expanded && !group.expandable,
        "empty: folded and without an arrow"
    );
    assert_eq!(shape(&h).len(), 4, "the drive stays open");
    h.take_effects();
    let drive = node(&h, "로컬 디스크 (C:)");
    h.command(Command::FavUnpin, Target::Node(drive));
    assert!(
        saved_favorites(&mut h).is_empty(),
        "a node that is no favorite"
    );
}

/// §8.6, 05 2: the menu of a tree row by its kind, and what pinning from it does.
#[test]
fn s04_8_6_tree_node_menus() {
    let mut h = tree(c_drive(), &[("C:\\work", "work")]);
    expand(&mut h, "즐겨찾기", true);
    let labels = |h: &Harness, row: &str| -> Vec<String> {
        let rows = h.menu(MenuId::TreeNode, Target::Node(node(h, row)));
        rows.into_iter().map(|r| r.0).collect()
    };
    assert_eq!(labels(&h, "로컬 디스크 (C:)"), ["즐겨찾기에 추가"]);
    assert_eq!(
        labels(&h, "work"),
        ["이름 바꾸기", "위로", "아래로", "즐겨찾기에서 제거"]
    );
    assert!(labels(&h, "즐겨찾기").is_empty());

    let drive = node(&h, "로컬 디스크 (C:)");
    h.command(Command::FavPin, Target::Node(drive));
    assert_eq!(favorite_labels(&h), ["work", "C:\\"]);
    // A favorite opens like any folder, in the tree and in the favorites panel.
    expand_with(&mut h, "work", "C:\\work", &["src"]);
    let panel: Vec<(u16, String)> = h
        .view()
        .favorites
        .into_iter()
        .map(|r| (r.depth, r.label))
        .collect();
    assert_eq!(
        panel,
        [
            (0, "work".to_string()),
            (1, "src".to_string()),
            (0, "C:\\".to_string())
        ]
    );
}

/// §13: a favorites command is not taken again until its save has answered.
#[test]
fn s04_13_a_running_favorite_command_is_held() {
    let mut h = tree(c_drive(), &[("C:\\a", "a"), ("C:\\b", "b"), ("C:\\c", "c")]);
    h.hold_saves();
    expand(&mut h, "즐겨찾기", true);
    h.command(Command::FavDown, Target::Node(node(&h, "a")));
    let save = asked(&mut h, |j| matches!(j, Job::SaveFavorites(_))).expect("saved at once");
    h.command(Command::FavDown, Target::Node(node(&h, "a")));
    assert_eq!(
        favorite_labels(&h),
        ["b", "a", "c"],
        "the second press waits"
    );
    h.reply(save, Reply::End(Err(Failure::Other("disk".into()))));
    assert_eq!(
        favorite_labels(&h),
        ["b", "a", "c"],
        "a failed save changes nothing shown"
    );
    h.command(Command::FavDown, Target::Node(node(&h, "a")));
    assert_eq!(favorite_labels(&h), ["b", "c", "a"]);
}

/// §8.7: after the hidden policy changed, the nodes already read are read again and what
/// was open stays open.
#[test]
fn s04_8_7_a_policy_change_rereads_and_keeps_the_place() {
    let mut h = tree(c_drive(), &[]);
    expand_with(
        &mut h,
        "로컬 디스크 (C:)",
        "C:\\",
        &["Users", "Temp", "Windows"],
    );
    expand_with(&mut h, "Users", "C:\\Users", &["tester"]);
    // Read, then folded again by the user.
    expand_with(&mut h, "Temp", "C:\\Temp", &["cache"]);
    expand(&mut h, "Temp", false);

    h.set_show_hidden(true);
    let fx = h.take_effects();
    let reads: Vec<_> = fx
        .jobs()
        .into_iter()
        .filter(|(_, j)| matches!(j, Job::TreeChildren { .. }))
        .collect();
    assert!(
        matches!(reads[..], [(_, Job::TreeChildren { folder, show_hidden: true })] if *folder == loc("C:\\")),
        "only the root already read is read again"
    );
    let c = reads[0].0;
    answer_children(
        &mut h,
        c,
        "C:\\",
        &[
            "Users",
            "$Recycle.Bin",
            "System Volume Information",
            "Temp",
            "Windows",
        ],
    );
    let fx = h.take_effects();
    let mut under: Vec<(CancelKey, String)> = fx
        .jobs()
        .into_iter()
        .filter_map(|(key, j)| match j {
            Job::TreeChildren { folder, .. } => Some((key, folder.display().to_display())),
            _ => None,
        })
        .collect();
    under.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        under.iter().map(|u| u.1.as_str()).collect::<Vec<_>>(),
        ["C:\\Temp", "C:\\Users"],
        "the children that were read are read in their turn"
    );
    answer_children(&mut h, under[1].0, "C:\\Users", &["tester", "Default"]);
    answer_children(&mut h, under[0].0, "C:\\Temp", &["cache"]);
    assert_eq!(
        shape(&h)[2..],
        [
            (1, "로컬 디스크 (C:)".to_string()),
            (2, "$Recycle.Bin".to_string()),
            (2, "System Volume Information".to_string()),
            (2, "Temp".to_string()),
            // B-7: read once is enough to be opened, folded or not.
            (3, "cache".to_string()),
            (2, "Users".to_string()),
            (3, "Default".to_string()),
            (3, "tester".to_string()),
            (2, "Windows".to_string()),
        ]
    );

    // A folder that cannot be read any more becomes childless; the rest goes on.
    let mut h = tree(c_drive(), &[]);
    expand_with(&mut h, "로컬 디스크 (C:)", "C:\\", &["Users"]);
    h.set_show_hidden(true);
    let key = asked(&mut h, |j| matches!(j, Job::TreeChildren { .. })).unwrap();
    h.reply(key, Reply::End(Err(Failure::Other("gone".into()))));
    assert_eq!(shape(&h).len(), 3);
    assert!(rows(&h)[2].expanded, "the root's own state is left alone");
}
