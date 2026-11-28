//! Spec 03 §2.3-4: while another folder is being opened the previous folder's rows stay on
//! screen until the first batch. Whatever is done to such a row is done to the item it shows,
//! in the folder it was read from (§14 공통, §15, §16, §12.4, 05 파일 드래그·파일 드롭).
use flexdir_core::command::{Command, Mods};
use flexdir_core::effect::{FileOp, Job, Slot, UiAction};
use flexdir_core::location::Location;
use flexdir_core::msg::{Button, DropEffect, DropPoint, Input, PointerEv, Target};
use flexdir_core::persist::FolderView;
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::viewmode::{Point, ViewMode};

fn shown(paths: &[Location]) -> Vec<String> {
    paths.iter().map(|p| p.display().to_display()).collect()
}

/// `C:\a` is listed, `C:\b` is being opened and has sent no row yet: its view state is
/// answered, so it is the tab's folder, and the rows drawn are still those of `C:\a`.
fn between_folders() -> Harness {
    let mut h = Harness::new();
    h.open("C:\\a", vec![dir("sub"), file("x.txt", 1024)]);
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\b".into(),
    });
    h.answer_view(None);
    h.take_effects();
    h.take_pictures();
    assert_eq!(h.names(), ["sub", "x.txt"], "the previous rows stay");
    assert_eq!(h.view().panes[0].address.text, "C:\\b");
    h
}

fn centre(h: &Harness, name: &str) -> Point {
    let rect = h.cell(name).expect("drawn");
    Point {
        x: rect.x + 2.0,
        y: rect.y + rect.h / 2.0,
    }
}

#[test]
fn s03_14_delete_copy_and_cut_take_the_row_where_it_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.select(&["x.txt"]);
    h.take_effects();

    h.command(Command::Delete, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Recycle(items)) => assert_eq!(shown(items), ["C:\\a\\x.txt"]),
        _ => panic!("delete recycles"),
    }
    for (cmd, cut) in [(Command::Copy, false), (Command::Cut, true)] {
        h.command(cmd, Target::Active);
        match h.take_effects().job(tab, Slot::FileOp) {
            Job::ClipboardSet { paths, cut: c } => {
                assert_eq!(shown(paths), ["C:\\a\\x.txt"], "{cmd:?}");
                assert_eq!(*c, cut);
            }
            _ => panic!("{cmd:?} fills the clipboard"),
        }
    }
}

#[test]
fn s05_05_a_drag_out_carries_the_row_where_it_was_read() {
    let mut h = between_folders();
    h.select(&["x.txt"]);
    h.take_effects();
    let at = centre(&h, "x.txt");
    h.advance_ms(1_000);
    h.pointer(PointerEv::Down {
        at,
        button: Button::Left,
        mods: Mods::default(),
        list_had_focus: true,
    });
    h.pointer(PointerEv::Move {
        at: Point {
            x: at.x + 40.0,
            y: at.y,
        },
        left_down: true,
        mods: Mods::default(),
    });
    let fx = h.take_effects();
    let dragged = fx.ui().into_iter().find_map(|a| match a {
        UiAction::DragOut { paths } => Some(shown(paths)),
        _ => None,
    });
    assert_eq!(dragged, Some(vec!["C:\\a\\x.txt".to_string()]));
}

#[test]
fn s03_15_enter_opens_the_row_where_it_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.select(&["x.txt"]);
    h.take_effects();
    h.command(Command::OpenFocused, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::Activate(at) => assert_eq!(at.display().to_display(), "C:\\a\\x.txt"),
        _ => panic!("a file goes to its program"),
    }
}

#[test]
fn s03_15_a_double_click_opens_the_folder_row_where_it_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    let at = centre(&h, "sub");
    h.click_at(at, Mods::default());
    h.take_effects();
    h.click_at(at, Mods::default());
    match h.take_effects().job(tab, Slot::ViewState) {
        Job::LoadFolderView(at) => assert_eq!(at.display().to_display(), "C:\\a\\sub"),
        _ => panic!("a folder opens in the tab"),
    }
}

#[test]
fn s03_12_a_rename_renames_the_row_where_it_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.select(&["x.txt"]);
    h.command(Command::BeginRename, Target::Active);
    h.take_effects();
    h.input(Input::RenameCommit {
        tab,
        text: "y.txt".into(),
    });
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Rename { item, new_name }) => {
            assert_eq!(item.display().to_display(), "C:\\a\\x.txt");
            assert_eq!(String::from_utf16_lossy(new_name), "y.txt");
        }
        _ => panic!("a rename is a file operation"),
    }
}

#[test]
fn s03_16_the_shell_menu_is_asked_for_the_row_where_it_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    let at = centre(&h, "x.txt");
    h.pointer(PointerEv::Up {
        at,
        button: Button::Right,
        mods: Mods::default(),
        screen: (10, 10),
    });
    match h.take_effects().job(tab, Slot::ShellMenu) {
        Job::ShellMenu { folder, names, .. } => {
            assert_eq!(folder.display().to_display(), "C:\\a");
            let names: Vec<String> = names.iter().map(|n| n.to_display()).collect();
            assert_eq!(names, ["x.txt"]);
        }
        _ => panic!("a right click asks for the shell menu"),
    }
}

/// §16, 05 파일 드래그: the shell menu and a drag out get the selection as the set gives it,
/// in the order it was made, not in screen order.
#[test]
fn s03_16_the_menu_and_a_drag_take_the_selection_in_the_order_it_was_made() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a", 1), file("b", 1), file("c", 1)]);
    let tab = h.active_tab();
    h.select(&["c", "a"]);
    h.take_effects();
    let at = centre(&h, "a");
    h.pointer(PointerEv::Up {
        at,
        button: Button::Right,
        mods: Mods::default(),
        screen: (10, 10),
    });
    match h.take_effects().job(tab, Slot::ShellMenu) {
        Job::ShellMenu { names, .. } => {
            let names: Vec<String> = names.iter().map(|n| n.to_display()).collect();
            assert_eq!(names, ["c", "a"]);
        }
        _ => panic!("a right click asks for the shell menu"),
    }

    // Long after the clicks that selected, so that this press is not their double click.
    h.advance_ms(1_000);
    h.pointer(PointerEv::Down {
        at,
        button: Button::Left,
        mods: Mods::default(),
        list_had_focus: true,
    });
    h.pointer(PointerEv::Move {
        at: Point {
            x: at.x + 40.0,
            y: at.y,
        },
        left_down: true,
        mods: Mods::default(),
    });
    let fx = h.take_effects();
    let dragged = fx.ui().into_iter().find_map(|a| match a {
        UiAction::DragOut { paths } => Some(shown(paths)),
        _ => None,
    });
    assert_eq!(
        dragged,
        Some(vec!["C:\\w\\c".to_string(), "C:\\w\\a".to_string()])
    );
}

/// With nothing selected the menu is the folder's own, and that folder is the tab's.
#[test]
fn s03_16_the_background_menu_is_the_current_folders() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.pointer(PointerEv::Up {
        at: Point { x: 700.0, y: 900.0 },
        button: Button::Right,
        mods: Mods::default(),
        screen: (10, 10),
    });
    match h.take_effects().job(tab, Slot::ShellMenu) {
        Job::ShellMenu { folder, names, .. } => {
            assert_eq!(folder.display().to_display(), "C:\\b");
            assert!(names.is_empty());
        }
        _ => panic!("a right click asks for the shell menu"),
    }
}

#[test]
fn s05_05_a_drop_on_a_folder_row_lands_where_the_row_was_read() {
    let mut h = between_folders();
    let tab = h.active_tab();
    let at = centre(&h, "sub");
    h.input(Input::FilesDropped {
        paths: vec!["C:\\src\\f".encode_utf16().collect()],
        at: DropPoint::Item { tab, at },
        effect: DropEffect::Copy,
    });
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Copy { dest, .. }) => assert_eq!(*dest, loc("C:\\a\\sub")),
        _ => panic!("a drop copies"),
    }
}

/// A drop on empty space goes to the folder the tab shows in its address.
#[test]
fn s05_05_a_drop_on_empty_space_lands_in_the_current_folder() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.input(Input::FilesDropped {
        paths: vec!["C:\\src\\f".encode_utf16().collect()],
        at: DropPoint::Item {
            tab,
            at: Point { x: 700.0, y: 900.0 },
        },
        effect: DropEffect::Copy,
    });
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Copy { dest, .. }) => assert_eq!(*dest, loc("C:\\b")),
        _ => panic!("a drop copies"),
    }
}

#[test]
fn s03_17_a_thumbnail_is_asked_for_the_row_where_it_was_read() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("x.txt", 1024)]);
    h.take_pictures();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\b".into(),
    });
    // Another view mode draws the rows anew, which asks for their pictures again.
    let mut tiles = FolderView::default();
    tiles.mode = ViewMode::Tiles;
    h.answer_view(Some(tiles));
    let asked: Vec<String> = h
        .take_pictures()
        .jobs()
        .into_iter()
        .filter_map(|(_, job)| match job {
            Job::Thumbnail { at, .. } => Some(at.display().to_display()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, ["C:\\a\\x.txt"]);
}

/// A row's path comes from the list it is in, never from the tab's folder: no reducer
/// module joins a folder and a name itself.
#[test]
fn s03_02_no_reducer_joins_a_folder_and_a_row_name_itself() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/update");
    for file in std::fs::read_dir(dir).expect("the reducer modules") {
        let path = file.expect("a module").path();
        let text = std::fs::read_to_string(&path).expect("readable");
        for joins in ["child_of_listing", ".child("] {
            assert!(!text.contains(joins), "{} uses {joins}", path.display());
        }
    }
}

/// A refresh pressed before the first batch rereads the new folder as a same-folder merge;
/// the list that comes out of it is the new folder's.
#[test]
fn s03_02_a_reread_before_the_first_batch_ends_with_the_new_folders_rows() {
    let mut h = between_folders();
    let tab = h.active_tab();
    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("x.txt", 1024)]);
    h.select(&["x.txt"]);
    h.take_effects();
    h.command(Command::Delete, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Recycle(items)) => assert_eq!(shown(items), ["C:\\b\\x.txt"]),
        _ => panic!("delete recycles"),
    }
}

/// Once the new folder's first row is in, rows and folder are one again.
#[test]
fn s03_14_after_the_first_batch_the_rows_are_the_new_folders() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("x.txt", 1024)]);
    h.open("C:\\b", vec![file("x.txt", 1024)]);
    let tab = h.active_tab();
    h.select(&["x.txt"]);
    h.take_effects();
    h.command(Command::Delete, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Recycle(items)) => assert_eq!(shown(items), ["C:\\b\\x.txt"]),
        _ => panic!("delete recycles"),
    }
}
