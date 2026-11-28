//! The core's menu rows as a native popup menu: its rows, their pictures, and the modal
//! loop that waits for a pick.
use flexdir_core::command::Command;
use flexdir_core::state::Pixels;
use flexdir_core::view::{MenuRowView, MenuView};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, PostMessageW, SetForegroundWindow, SetMenuItemInfoW,
    TrackPopupMenuEx, HMENU, MENUITEMINFOW, MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MIIM_BITMAP, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::bridge::menu_commands;

/// The pixels of the picture a row names; `None` when they never arrived.
pub type Pictures<'a> = &'a dyn Fn(usize) -> Option<Pixels>;

/// A popup menu and the bitmaps its rows show, alive together.
pub struct Popup {
    menu: HMENU,
    bitmaps: Vec<HBITMAP>,
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: the menu was made by `CreatePopupMenu` and is destroyed once, a submenu
        // appended to it going with it; the bitmaps were made here and no menu uses them
        // any more.
        unsafe {
            let _ = DestroyMenu(self.menu);
            for bitmap in self.bitmaps.drain(..) {
                let _ = DeleteObject(bitmap.into());
            }
        }
    }
}

impl Popup {
    /// A menu of `rows`. A command row's id is its place among the menu's command rows,
    /// submenus included, counted from 1 (0 is "nothing chosen").
    pub fn build(rows: &[MenuRowView], pictures: Pictures) -> Option<Popup> {
        // SAFETY: makes a menu this `Popup` owns from here on.
        let menu = unsafe { CreatePopupMenu() }.ok()?;
        let mut popup = Popup {
            menu,
            bitmaps: Vec::new(),
        };
        popup.fill(menu, rows, &mut 1, pictures).ok()?;
        Some(popup)
    }

    /// The menu's handle, as a number.
    pub fn handle(&self) -> isize {
        self.menu.0 as isize
    }

    fn fill(
        &mut self,
        menu: HMENU,
        rows: &[MenuRowView],
        next_id: &mut usize,
        pictures: Pictures,
    ) -> windows::core::Result<()> {
        for row in rows {
            match row {
                // SAFETY: `menu` is a live popup menu.
                MenuRowView::Separator => unsafe {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?
                },
                MenuRowView::Item {
                    label,
                    checked,
                    enabled,
                    image,
                    ..
                } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    // SAFETY: `menu` is a live popup menu; the label outlives the call.
                    unsafe { AppendMenuW(menu, flags, *next_id, &HSTRING::from(label.as_str()))? };
                    let bitmap = image.and_then(pictures).and_then(|p| bitmap_of(&p));
                    if let Some(bitmap) = bitmap {
                        self.bitmaps.push(bitmap);
                        let info = MENUITEMINFOW {
                            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                            fMask: MIIM_BITMAP,
                            hbmpItem: bitmap,
                            ..Default::default()
                        };
                        // SAFETY: the row just appended, by its id; the bitmap lives as
                        // long as the menu.
                        unsafe { SetMenuItemInfoW(menu, *next_id as u32, false, &info)? };
                    }
                    *next_id += 1;
                }
                MenuRowView::Submenu { label, rows } => {
                    // SAFETY: the submenu belongs to `menu` once appended and goes with it.
                    let sub = unsafe { CreatePopupMenu() }?;
                    let flags: MENU_ITEM_FLAGS = MF_POPUP;
                    unsafe {
                        AppendMenuW(menu, flags, sub.0 as usize, &HSTRING::from(label.as_str()))?
                    };
                    self.fill(sub, rows, next_id, pictures)?;
                }
            }
        }
        Ok(())
    }
}

/// A top-down 32-bit bitmap of premultiplied BGRA, which is how a menu draws a picture
/// with its transparency.
fn bitmap_of(pixels: &Pixels) -> Option<HBITMAP> {
    let (w, h) = (i32::try_from(pixels.w).ok()?, i32::try_from(pixels.h).ok()?);
    let len = pixels.w as usize * pixels.h as usize * 4;
    if len == 0 || pixels.rgba.len() != len {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: a local header and out pointer; on success `bits` is valid for `len` bytes
    // while the bitmap lives.
    unsafe {
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let out = std::slice::from_raw_parts_mut(bits.cast::<u8>(), len);
        let (bgra, rgba) = (out.as_chunks_mut::<4>().0, pixels.rgba.as_chunks::<4>().0);
        for (bgra, &[r, g, b, a]) in bgra.iter_mut().zip(rgba) {
            *bgra = [b, g, r, a];
        }
        Some(bitmap)
    }
}

/// Shows `menu` at a screen point and waits in the menu's own loop until a row is picked
/// or the menu goes away.
pub(crate) fn track(
    hwnd: isize,
    menu: &MenuView,
    at: (i32, i32),
    pictures: Pictures,
) -> Option<Command> {
    let owner = HWND(hwnd as *mut _);
    let popup = Popup::build(&menu.rows, pictures)?;
    // SAFETY: the menu is ours until `popup` drops; `owner` is our own live window.
    let chosen = unsafe {
        // Without it the menu does not close on a click elsewhere.
        let _ = SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenuEx(popup.menu, flags.0, at.0, at.1, owner, None);
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        chosen.0
    };
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    menu_commands(&menu.rows).get(index).copied()
}
