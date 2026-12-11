//! Spec 05 drag and drop (§5): our `IDropTarget` called directly with real shell data objects,
//! no mouse and no window; and the drag-out data object read back in memory. The modal
//! `SHDoDragDrop` loop is never entered.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{IDropTarget, DROPEFFECT};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IShellItemArray, SHCreateDataObject, SHCreateShellItemArrayFromIDLists,
    SHParseDisplayName,
};

use flexdir_core::location::Location;
use flexdir_core::msg::DropEffect;
use flexdir_win::dragdrop::{
    data_object, drop_target, dropped_paths, effect_value, keys, DropEvent, Keys,
};
use limit::within;
use sta::on_sta;
use temp::TempDir;

const LIMIT: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

const NONE: Keys = Keys {
    ctrl: false,
    shift: false,
    alt: false,
};

#[rustfmt::skip]
const KEYS: &[(u32, Keys)] = &[
    (0x00, NONE),
    (0x08, Keys { ctrl: true, ..NONE }),   // MK_CONTROL
    (0x04, Keys { shift: true, ..NONE }),  // MK_SHIFT
    (0x0C, Keys { ctrl: true, shift: true, alt: false }),
    (0x20, Keys { alt: true, ..NONE }),    // MK_ALT
    (0x28, Keys { ctrl: true, alt: true, shift: false }),
    // Mouse buttons are not modifiers.
    (0x01, NONE),
    (0x13, NONE),
];

#[test]
fn s05_5_modifier_keys_from_the_drop_events_own_state() {
    for &(state, expected) in KEYS {
        assert_eq!(keys(state), expected, "{state:#x}");
    }
}

#[rustfmt::skip]
const EFFECTS: &[(DropEffect, u32, u32)] = &[
    (DropEffect::Copy, 3, 1),
    (DropEffect::Move, 3, 2),
    (DropEffect::Link, 7, 4),
    (DropEffect::None, 7, 0),
    // Derived from OLE: the answer must be one the source allows.
    (DropEffect::Move, 1, 0),
    (DropEffect::Link, 3, 0),
];

#[test]
fn s05_5_effect_values() {
    for &(effect, allowed, value) in EFFECTS {
        assert_eq!(effect_value(effect, allowed), value, "{effect:?} {allowed}");
    }
}

/// The shell's own data object for real files, as Explorer would hand it over.
fn shell_data(paths: &[PathBuf]) -> IDataObject {
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| {
                let mut pidl = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(p.as_os_str()), None, &mut pidl, 0, None)
                    .unwrap();
                pidl
            })
            .collect();
        let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| p.cast_const()).collect();
        let array: IShellItemArray = SHCreateShellItemArrayFromIDLists(&list).unwrap();
        let data = array.BindToHandler(None, &BHID_DataObject).unwrap();
        for p in pidls {
            windows::Win32::System::Com::CoTaskMemFree(Some(p as *const _));
        }
        data
    }
}

/// A target whose handler records each event and answers from `answers` in turn.
fn recording(answers: Vec<DropEffect>) -> (IDropTarget, Rc<RefCell<Vec<DropEvent>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let answers = RefCell::new(answers.into_iter());
    let target = drop_target(move |e| {
        log.borrow_mut().push(e);
        answers.borrow_mut().next().unwrap_or(DropEffect::None)
    });
    (target, seen)
}

fn pt(x: i32, y: i32) -> POINTL {
    POINTL { x, y }
}

#[test]
fn s05_5_a_real_shell_drop_reaches_the_handler() {
    let dir = TempDir::new("drop-shell");
    let names = ["가나다.txt", "b c.bin"];
    let files: Vec<PathBuf> = names.iter().map(|n| dir.path().join(n)).collect();
    for f in &files {
        std::fs::write(f, b"drop").unwrap();
    }
    let expected: Vec<Vec<u16>> = names
        .iter()
        .map(|n| {
            dir.location()
                .child(&wide(n))
                .unwrap()
                .display()
                .units()
                .to_vec()
        })
        .collect();
    let (events, effects) = on_sta(LIMIT, move || unsafe {
        let data = shell_data(&files);
        let answers = vec![DropEffect::Copy, DropEffect::Move, DropEffect::Copy];
        let (target, seen) = recording(answers);
        let mut effects = Vec::new();
        let mut effect = DROPEFFECT(7);
        target
            .DragEnter(&data, MODIFIERKEYS_FLAGS(0x08), pt(10, 20), &mut effect)
            .unwrap();
        effects.push(effect.0);
        let mut effect = DROPEFFECT(7);
        target
            .DragOver(MODIFIERKEYS_FLAGS(0x04), pt(30, 40), &mut effect)
            .unwrap();
        effects.push(effect.0);
        let mut effect = DROPEFFECT(7);
        target
            .Drop(&data, MODIFIERKEYS_FLAGS(0), pt(-5, 60), &mut effect)
            .unwrap();
        effects.push(effect.0);
        let events = seen.borrow().clone();
        (events, effects)
    });
    assert_eq!(
        events,
        vec![
            DropEvent::Enter {
                paths: expected.clone().into(),
                keys: Keys { ctrl: true, ..NONE },
                at: (10, 20)
            },
            DropEvent::Over {
                paths: expected.clone().into(),
                keys: Keys {
                    shift: true,
                    ..NONE
                },
                at: (30, 40)
            },
            DropEvent::Drop {
                paths: expected,
                keys: NONE,
                at: (-5, 60)
            },
        ]
    );
    assert_eq!(effects, vec![1, 2, 1]);
}

#[test]
fn s05_5_without_files_the_handler_is_told_so() {
    let events = on_sta(LIMIT, || unsafe {
        let empty: IDataObject = SHCreateDataObject(None, None, None).unwrap();
        let (target, seen) = recording(vec![DropEffect::None, DropEffect::None]);
        let mut effect = DROPEFFECT(7);
        target
            .DragEnter(&empty, MODIFIERKEYS_FLAGS(0), pt(1, 2), &mut effect)
            .unwrap();
        assert_eq!(effect.0, 0);
        target.DragLeave().unwrap();
        let events = seen.borrow().clone();
        events
    });
    assert_eq!(
        events,
        vec![
            DropEvent::Enter {
                paths: Vec::new().into(),
                keys: NONE,
                at: (1, 2)
            },
            DropEvent::Leave,
        ]
    );
}

#[test]
fn s05_5_the_drag_out_data_object_carries_display_paths() {
    let paths = vec![
        Location::parse(&wide(r"C:\Temp\가나다.txt")).unwrap(),
        Location::parse(&wide(r"\\10.10.10.23\home\a b.txt")).unwrap(),
        Location::parse(&wide(&format!(r"C:\{}\long.txt", "d".repeat(300)))).unwrap(),
    ];
    let expected: Vec<Vec<u16>> = paths.iter().map(|p| p.display().units().to_vec()).collect();
    let back = on_sta(LIMIT, move || {
        let data = data_object(&paths).unwrap();
        dropped_paths(&data)
    });
    assert_eq!(back, expected);
}

#[test]
fn s05_5_our_own_drag_drops_onto_our_own_target() {
    let at = Location::parse(&wide(r"C:\Temp\a.txt")).unwrap();
    let events = on_sta(LIMIT, move || unsafe {
        let data = data_object(std::slice::from_ref(&at)).unwrap();
        let (target, seen) = recording(vec![DropEffect::Copy, DropEffect::Copy]);
        let mut effect = DROPEFFECT(3);
        target
            .DragEnter(&data, MODIFIERKEYS_FLAGS(0), pt(0, 0), &mut effect)
            .unwrap();
        target
            .Drop(&data, MODIFIERKEYS_FLAGS(0), pt(0, 0), &mut effect)
            .unwrap();
        let events = seen.borrow().clone();
        events
    });
    assert_eq!(
        events[1],
        DropEvent::Drop {
            paths: vec![wide(r"C:\Temp\a.txt")],
            keys: NONE,
            at: (0, 0)
        }
    );
}

#[test]
fn s05_5_off_an_sta_no_data_object_is_made() {
    let r = within(LIMIT, || data_object(&[]).is_err());
    assert!(r);
}
