//! Spec 03 §13: a new folder, and the rename that follows it once the watch brings it in.
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::{Failure, FileOp, Job, Reply, Slot, UiAction};
use flexdir_core::error::ErrorKind;
use flexdir_core::item::FolderChange;
use flexdir_core::msg::Target;
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::text::WStr;

fn new_folder(h: &mut Harness) {
    let shift_ctrl = Mods {
        ctrl: true,
        shift: true,
        alt: false,
    };
    h.key(Zone::List, shift_ctrl, Vk::letter(b'N'), None);
}

#[test]
fn s03_13_without_a_folder_nothing_happens() {
    let mut h = Harness::new();
    h.take_effects();
    new_folder(&mut h);
    assert!(h.take_effects().is_empty());
}

/// Steps 2-3: the rename starts on the name the folder got, not the one asked for; the list,
/// selection and focus wait for the watch. The editor opens when the row arrives.
#[test]
fn s03_13_the_created_name_is_renamed() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a", 1)]);
    h.select(&["a"]);
    let tab = h.active_tab();
    h.take_effects();
    new_folder(&mut h);
    let fx = h.take_effects();
    match fx.job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::NewFolder { parent, name }) => {
            assert_eq!(*parent, loc("C:\\w"));
            assert_eq!(String::from_utf16_lossy(name), "새 폴더");
        }
        _ => panic!("a new folder"),
    }
    let op = fx.io(tab, Slot::FileOp);
    new_folder(&mut h);
    assert!(h.take_effects().is_empty(), "not again while it runs");

    h.reply(op, Reply::Created(loc("C:\\w\\새 폴더 (2)")));
    let fx = h.take_effects();
    assert!(fx
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusRenameEditor(t) if *t == tab)));
    assert_eq!(h.names(), ["a"]);
    assert!(h.area().rename.is_none(), "not listed yet");
    assert_eq!(h.selected(), ["a"]);
    assert_eq!(h.focused().as_deref(), Some("a"));

    h.change(
        vec![FolderChange::Added(WStr::from("새 폴더 (2)"))],
        vec![dir("새 폴더 (2)")],
    );
    let editor = h.area().rename.expect("the row came in");
    assert_eq!(editor.text, "새 폴더 (2)");
    assert_eq!(editor.select, (0, "새 폴더 (2)".len()));
    new_folder(&mut h);
    assert_eq!(
        h.take_effects().count(tab, Slot::FileOp),
        1,
        "enabled again"
    );
}

/// Step 4: a refused folder is a status line and no rename.
#[test]
fn s03_13_a_refused_folder_says_why() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![]);
    let tab = h.active_tab();
    h.take_effects();
    h.command(Command::NewFolder, Target::Active);
    let op = h.take_effects().io(tab, Slot::FileOp);
    h.reply(
        op,
        Reply::End(Err(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("C:\\w"),
            code: 5,
        })),
    );
    assert_eq!(h.status(), "액세스가 거부되었습니다 — C:\\w");
    assert!(h.area().rename.is_none());
}
