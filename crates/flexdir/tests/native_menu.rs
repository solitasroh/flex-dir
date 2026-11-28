//! The native menu built from the core's rows, read back from the OS without showing it:
//! which rows there are, and the pictures on the rows that name one.
#![cfg(windows)]

use std::sync::Arc;

use flexdir::menu::Popup;
use flexdir_core::command::Command;
use flexdir_core::state::Pixels;
use flexdir_core::view::MenuRowView;
use windows::Win32::Graphics::Gdi::{GetObjectW, BITMAP, HBITMAP};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemInfoW, GetSubMenu, HMENU, MENUITEMINFOW, MFS_CHECKED, MFS_GRAYED,
    MIIM_BITMAP, MIIM_ID, MIIM_STATE,
};

fn item(cmd: Command, image: Option<usize>, checked: bool, enabled: bool) -> MenuRowView {
    MenuRowView::Item {
        cmd,
        label: "행".into(),
        checked,
        enabled,
        image,
    }
}

/// A 2x1 picture, premultiplied RGBA: opaque red, then half-transparent green.
fn picture() -> Pixels {
    Pixels {
        w: 2,
        h: 1,
        rgba: Arc::from([0xff, 0, 0, 0xff, 0, 0x80, 0, 0x80]),
    }
}

/// Id, state and picture of the row at `index`.
fn row(menu: HMENU, index: u32) -> (u32, u32, HBITMAP) {
    let mut info = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_ID | MIIM_STATE | MIIM_BITMAP,
        ..Default::default()
    };
    // SAFETY: a live menu and a local structure with its size set.
    unsafe { GetMenuItemInfoW(menu, index, true, &mut info) }.expect("the row reads");
    (info.wID, info.fState.0, info.hbmpItem)
}

/// Width, height and the bytes of a 32-bit bitmap, as the OS holds them.
fn bits(bitmap: HBITMAP) -> (i32, i32, Vec<u8>) {
    let mut found = BITMAP::default();
    let size = std::mem::size_of::<BITMAP>() as i32;
    // SAFETY: a live bitmap and a local structure of the size told; a DIB section's bits
    // stay valid while the bitmap lives.
    unsafe {
        let got = GetObjectW(
            bitmap.into(),
            size,
            Some((&mut found as *mut BITMAP).cast()),
        );
        assert_eq!(got, size);
        assert_eq!(found.bmBitsPixel, 32);
        let len = (found.bmWidth * found.bmHeight * 4) as usize;
        let bytes = std::slice::from_raw_parts(found.bmBits as *const u8, len).to_vec();
        (found.bmWidth, found.bmHeight, bytes)
    }
}

#[test]
fn a_row_that_names_a_picture_carries_it_and_the_others_carry_none() {
    let rows = [
        item(Command::OpenKnownFolder(0), Some(7), false, true),
        item(Command::OpenKnownFolder(1), Some(8), false, true),
        MenuRowView::Separator,
        item(Command::Refresh, None, true, false),
        MenuRowView::Submenu {
            label: "하위".into(),
            rows: vec![item(Command::OpenKnownFolder(2), Some(7), false, true)],
        },
    ];
    // Key 8 names a picture that never arrived.
    let popup = Popup::build(&rows, &|key| (key == 7).then(picture)).expect("the menu builds");
    let menu = HMENU(popup.handle() as *mut _);
    // SAFETY: a live menu.
    assert_eq!(unsafe { GetMenuItemCount(Some(menu)) }, 5);

    let (id, state, bitmap) = row(menu, 0);
    assert_eq!((id, state), (1, 0));
    // The OS draws a menu picture as premultiplied BGRA, first row first.
    assert_eq!(
        bits(bitmap),
        (2, 1, vec![0, 0, 0xff, 0xff, 0, 0x80, 0, 0x80])
    );

    let (id, _, bitmap) = row(menu, 1);
    assert_eq!(id, 2);
    assert!(bitmap.is_invalid(), "no picture arrived for this row");

    let (id, state, bitmap) = row(menu, 3);
    assert_eq!(id, 3);
    assert_ne!(state & MFS_CHECKED.0, 0, "checked");
    assert_ne!(state & MFS_GRAYED.0, 0, "greyed");
    assert!(bitmap.is_invalid());

    // SAFETY: a live menu.
    let sub = unsafe { GetSubMenu(menu, 4) };
    let (id, _, bitmap) = row(sub, 0);
    assert_eq!(id, 4, "rows are numbered through submenus");
    assert_eq!(bits(bitmap).0, 2);
}
