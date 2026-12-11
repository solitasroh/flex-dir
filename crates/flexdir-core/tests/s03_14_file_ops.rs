//! Spec 03 §14: copy, cut, paste, delete, the other pane, and drops (§14.1). The list is never
//! edited here; failures are status lines.
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::{Failure, FileOp, Job, Reply, Slot};
use flexdir_core::location::Location;
use flexdir_core::msg::{DropEffect, DropPoint, Input, Target};
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::update::files::drop_effect;
use flexdir_core::viewmode::Point;

fn shown(paths: &[Location]) -> Vec<String> {
    paths.iter().map(|p| p.display().to_display()).collect()
}

fn opened(path: &str, entries: &[&str]) -> Harness {
    let mut h = Harness::new();
    h.open(path, entries.iter().map(|n| file(n, 1024)).collect());
    h.take_effects();
    h
}

/// §14 공통 and the table's copy and cut rows: the selection in screen order goes to the
/// clipboard; with nothing selected the command is disabled.
#[test]
fn s03_14_copy_and_cut_fill_the_clipboard_in_screen_order() {
    for (cmd, cut) in [(Command::Copy, false), (Command::Cut, true)] {
        let mut h = opened("C:\\w", &["a", "b", "c"]);
        let tab = h.active_tab();
        h.command(cmd, Target::Active);
        assert!(h.take_effects().is_empty(), "{cmd:?} with nothing selected");
        h.select(&["c", "a"]);
        h.take_effects();
        h.command(cmd, Target::Active);
        let fx = h.take_effects();
        match fx.job(tab, Slot::FileOp) {
            Job::ClipboardSet { paths, cut: c } => {
                assert_eq!(shown(paths), ["C:\\w\\a", "C:\\w\\c"], "{cmd:?}");
                assert_eq!(*c, cut);
            }
            _ => panic!("{cmd:?}"),
        }
        h.reply(fx.io(tab, Slot::FileOp), Reply::End(Ok(())));
        assert_eq!(
            h.selected(),
            ["a", "c"],
            "{cmd:?} leaves the list and selection"
        );
    }
}

fn pasted(h: &mut Harness, paths: &[&str], cut: bool) -> Option<FileOp> {
    let tab = h.active_tab();
    h.command(Command::Paste, Target::Active);
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::FileOp), Job::ClipboardGet));
    let read = fx.io(tab, Slot::FileOp);
    h.reply(
        read,
        Reply::Paste {
            paths: paths.iter().map(|p| loc(p)).collect(),
            cut,
        },
    );
    let fx = h.take_effects();
    fx.try_io(tab, Slot::FileOp)?;
    match fx.job(tab, Slot::FileOp) {
        Job::FileOp(op) => Some(match op {
            FileOp::Copy { sources, dest } => FileOp::Copy {
                sources: sources.clone(),
                dest: dest.clone(),
            },
            FileOp::Move { sources, dest } => FileOp::Move {
                sources: sources.clone(),
                dest: dest.clone(),
            },
            _ => panic!("paste copies or moves"),
        }),
        _ => panic!("paste copies or moves"),
    }
}

/// Paste: copy or move into the current folder; an empty clipboard is nothing; B-6 (03
/// uncertain 13): a cut pasted where it came from still goes to the shell.
#[test]
fn s03_14_paste_copies_or_moves_into_the_current_folder() {
    let mut h = opened("C:\\w", &["a"]);
    match pasted(&mut h, &["C:\\src\\x", "C:\\src\\y"], false) {
        Some(FileOp::Copy { sources, dest }) => {
            assert_eq!(shown(&sources), ["C:\\src\\x", "C:\\src\\y"]);
            assert_eq!(dest, loc("C:\\w"));
        }
        _ => panic!("a copy"),
    }
    let mut h = opened("C:\\w", &["a"]);
    assert!(matches!(
        pasted(&mut h, &["C:\\src\\x"], true),
        Some(FileOp::Move { .. })
    ));
    let mut h = opened("C:\\w", &["a"]);
    assert!(pasted(&mut h, &[], false).is_none());
    let mut h = opened("C:\\w", &["a"]);
    assert!(matches!(
        pasted(&mut h, &["C:\\w\\a"], true),
        Some(FileOp::Move { .. })
    ));

    let mut h = Harness::new();
    h.take_effects();
    h.command(Command::Paste, Target::Active);
    assert!(h.take_effects().is_empty(), "no folder, no paste");
}

/// Delete: the selection to the recycle bin; a failure is a status line, not the error
/// status, and the command comes back once the operation ended.
#[test]
fn s03_14_delete_recycles_and_reports_failure() {
    let mut h = opened("C:\\w", &["a", "b"]);
    let tab = h.active_tab();
    h.select(&["b"]);
    h.take_effects();
    h.command(Command::Delete, Target::Active);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::FileOp), Job::FileOp(FileOp::Recycle(items)) if shown(items) == ["C:\\w\\b"])
    );
    h.command(Command::Delete, Target::Active);
    assert!(h.take_effects().is_empty(), "not again while it runs");
    h.reply(
        fx.io(tab, Slot::FileOp),
        Reply::End(Err(Failure::Other("boom".into()))),
    );
    assert_eq!(h.status(), "작업을 마치지 못했습니다 — boom");
    assert!(!h.status_bar().error);
    assert_eq!(h.names(), ["a", "b"]);
    h.command(Command::Delete, Target::Active);
    assert_eq!(h.take_effects().count(tab, Slot::FileOp), 1);
}

/// Shift+Delete (E-10): the selection is deleted for good, not recycled; the shell asks first.
/// Delete alone still recycles.
#[test]
fn s03_14_shift_delete_deletes_for_good() {
    let mut h = opened("C:\\w", &["a", "b"]);
    let tab = h.active_tab();
    h.select(&["b"]);
    h.take_effects();
    let shift = Mods {
        ctrl: false,
        shift: true,
        alt: false,
    };
    h.key(Zone::List, shift, Vk::DELETE, None);
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(tab, Slot::FileOp), Job::FileOp(FileOp::Delete(items)) if shown(items) == ["C:\\w\\b"])
    );
    h.key(Zone::List, shift, Vk::DELETE, None);
    assert!(h.take_effects().is_empty(), "not again while it runs");
    h.reply(fx.io(tab, Slot::FileOp), Reply::End(Ok(())));
    h.key(Zone::List, Mods::default(), Vk::DELETE, None);
    assert!(matches!(
        h.take_effects().job(tab, Slot::FileOp),
        Job::FileOp(FileOp::Recycle(_))
    ));
}

/// Spec 04 §2.4: with one pane there is no other pane to copy or move to.
#[test]
fn s03_14_a_single_pane_has_no_other_pane() {
    let mut h = opened("C:\\w", &["a"]);
    h.select(&["a"]);
    h.take_effects();
    h.command(Command::CopyToOther, Target::Active);
    h.command(Command::MoveToOther, Target::Active);
    assert!(h.take_effects().is_empty());
}

/// (keys held, dragged paths, the folder the pane shows, effect)
type Case<'a> = (Mods, &'a [Vec<u16>], Option<&'a str>, DropEffect);

/// 05 파일 드롭 (E-9): the effect a drop shows, by the keys held during the drag and, with no
/// key, by whether every dragged path is on the volume of the folder under the pane: the
/// same drive or share moves, another copies, as in Explorer.
#[test]
fn s05_05_drop_effect_by_modifiers_and_volume() {
    const NO: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: false,
    };
    let item = DropPoint::Item {
        tab: flexdir_core::state::TabId(2),
        at: Point::default(),
    };
    let w = |p: &str| p.encode_utf16().collect::<Vec<u16>>();
    let c_temp = [w("C:\\Temp\\a.txt"), w("c:\\b.txt")];
    let d_file = [w("C:\\Temp\\a.txt"), w("D:\\b.txt")];
    let share = [w("\\\\nas\\home\\a.txt")];
    let other_share = [w("\\\\nas\\data\\a.txt")];
    let broken = [w("")];
    #[rustfmt::skip]
    let cases: &[Case] = &[
        (NO,                                   &c_temp,      Some("C:\\Temp"),       DropEffect::Move),
        (NO,                                   &d_file,      Some("C:\\Temp"),       DropEffect::Copy),
        (NO,                                   &share,       Some("\\\\NAS\\Home\\x"),  DropEffect::Move),
        (NO,                                   &other_share, Some("\\\\nas\\home"),     DropEffect::Copy),
        (NO,                                   &share,       Some("C:\\Temp"),       DropEffect::Copy),
        (NO,                                   &c_temp,      None,                  DropEffect::Copy),
        (NO,                                   &broken,      Some("C:\\Temp"),       DropEffect::Copy),
        (Mods { ctrl: true, ..NO },            &c_temp,      Some("C:\\Temp"),       DropEffect::Copy),
        (Mods { shift: true, ..NO },           &d_file,      Some("C:\\Temp"),       DropEffect::Move),
        (Mods { ctrl: true, shift: true, ..NO }, &d_file,    Some("C:\\Temp"),       DropEffect::Move),
        (Mods { alt: true, ..NO },             &c_temp,      Some("C:\\Temp"),       DropEffect::None),
        (Mods { shift: true, alt: true, ..NO }, &c_temp,     Some("C:\\Temp"),       DropEffect::None),
    ];
    for &(mods, sources, dest, effect) in cases {
        let dest = dest.map(loc);
        assert_eq!(
            drop_effect(&item, mods, sources, dest.as_ref()),
            effect,
            "{mods:?} {dest:?}"
        );
    }
    assert_eq!(
        drop_effect(&DropPoint::Tree, NO, &c_temp, None),
        DropEffect::Link
    );
    assert_eq!(
        drop_effect(
            &DropPoint::TabStrip(flexdir_core::state::PaneId(1)),
            NO,
            &c_temp,
            None
        ),
        DropEffect::None
    );
}

/// 05 파일 드롭: the pane's view names the folder its active tab shows, which a drop over it
/// is weighed against.
#[test]
fn s05_05_a_pane_view_names_its_folder() {
    let h = opened("C:\\w", &["a"]);
    assert_eq!(h.view().panes[0].folder, Some(loc("C:\\w")));
}

fn dropped(
    h: &mut Harness,
    paths: &[&str],
    at: Point,
    effect: DropEffect,
) -> Option<(bool, Vec<String>, String)> {
    let tab = h.active_tab();
    h.input(Input::FilesDropped {
        paths: paths.iter().map(|p| p.encode_utf16().collect()).collect(),
        at: DropPoint::Item { tab, at },
        effect,
    });
    let fx = h.take_effects();
    fx.try_io(tab, Slot::FileOp)?;
    match fx.job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Copy { sources, dest }) => {
            Some((false, shown(sources), dest.display().to_display()))
        }
        Job::FileOp(FileOp::Move { sources, dest }) => {
            Some((true, shown(sources), dest.display().to_display()))
        }
        _ => panic!("a drop copies or moves"),
    }
}

const EMPTY: Point = Point { x: 10.0, y: 500.0 };

/// (dropped paths, a move, the sources the operation gets; none = no operation)
type DropRow = (
    &'static [&'static str],
    bool,
    Option<&'static [&'static str]>,
);

/// §14.1 table, dropped on empty space of a pane showing `C:\Dst`.
#[test]
fn s03_14_1_drops() {
    #[rustfmt::skip]
    const CASES: &[DropRow] = &[
        (&["C:\\Src\\a.txt", "C:\\Src\\b.txt"], false, Some(&["C:\\Src\\a.txt", "C:\\Src\\b.txt"])),
        (&["C:\\Src\\a.txt"], true, Some(&["C:\\Src\\a.txt"])),
        (&["docs", "C:\\Src\\a.txt"], false, Some(&["C:\\Src\\a.txt"])),
        (&["docs", ""], false, None),
        (&[], false, None),
        (&["C:\\Dst\\a.txt", "C:\\Dst\\b.txt"], true, None),
        (&["C:\\Dst\\a.txt", "C:\\Src\\b.txt"], true, Some(&["C:\\Src\\b.txt"])),
        (&["C:\\Dst\\a.txt"], false, None),
        (&["C:\\Dst\\a.txt", "C:\\Src\\b.txt"], false, Some(&["C:\\Src\\b.txt"])),
        // derived: the folder itself
        (&["C:\\Dst"], false, None),
    ];
    for &(paths, moving, expected) in CASES {
        let mut h = opened("C:\\Dst", &["x"]);
        let effect = if moving {
            DropEffect::Move
        } else {
            DropEffect::Copy
        };
        let got = dropped(&mut h, paths, EMPTY, effect);
        let expected = expected.map(|e| {
            (
                moving,
                e.iter().map(|s| s.to_string()).collect(),
                "C:\\Dst".to_string(),
            )
        });
        assert_eq!(got, expected, "{paths:?} move={moving}");
    }
}

/// 05 파일 드롭: on a folder item the drop goes into it (`C:\Dst\sub` onto itself is
/// nothing); on a file or empty space into the pane's folder; Alt's "none" does nothing.
#[test]
fn s05_05_where_a_drop_lands() {
    let mut h = Harness::new();
    h.open("C:\\Dst", vec![dir("sub"), file("f.txt", 1)]);
    h.take_effects();
    let on_sub = Point { x: 10.0, y: 12.0 };
    let on_file = Point { x: 10.0, y: 36.0 };
    assert_eq!(
        dropped(&mut h, &["C:\\Src\\a"], on_sub, DropEffect::Copy).map(|d| d.2),
        Some("C:\\Dst\\sub".into())
    );
    assert_eq!(
        dropped(&mut h, &["C:\\Src\\a"], on_file, DropEffect::Copy).map(|d| d.2),
        Some("C:\\Dst".into())
    );
    assert_eq!(
        dropped(&mut h, &["C:\\Dst\\sub"], on_sub, DropEffect::Copy),
        None
    );
    assert_eq!(
        dropped(&mut h, &["C:\\Src\\a"], EMPTY, DropEffect::None),
        None
    );

    let mut h = Harness::new();
    h.take_effects();
    assert_eq!(
        dropped(&mut h, &["C:\\Src\\a"], EMPTY, DropEffect::Copy),
        None,
        "no folder"
    );
}
