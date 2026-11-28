//! The tray icon: a hidden top-level window and `Shell_NotifyIconW`. Spec 06 §8.
//!
//! Not a message-only window: those get no broadcasts, and `TaskbarCreated` (Explorer
//! restarted, every icon gone) is one. Callbacks run on the thread that made the tray, the
//! UI thread. The menu comes as rows and the choice goes back as a `Command`.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, GetCursorPos, GetWindowLongPtrW, PostMessageW,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW,
    TrackPopupMenuEx, GWLP_USERDATA, HICON, HMENU, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_LBUTTONDBLCLK,
    WM_MBUTTONDBLCLK, WM_NULL, WM_RBUTTONDBLCLK, WM_RBUTTONUP, WM_USER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

use flexdir_core::command::Command;
use flexdir_core::view::MenuRowView;

use crate::Failure;

pub const TOOLTIP: &str = "flex-dir";
/// The icon's callback message, WinForms `NotifyIcon`'s number. Its lParam is the mouse
/// message itself (the icon is added without `NIM_SETVERSION`, as WinForms adds it).
pub const CALLBACK: u32 = WM_USER + 1024;

const CLASS: PCWSTR = w!("flex-dir tray");
const ICON_ID: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// Double click with any button: the same as the menu's "창 열기".
    Open,
    /// Right button released: show the menu (`Tray::popup`).
    Menu,
}

/// NotifyIcon raises DoubleClick for a left, right or middle double click and opens its
/// menu on the right button's release; a single left click does nothing.
pub fn tray_event(mouse: u32) -> Option<TrayEvent> {
    match mouse {
        WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK => Some(TrayEvent::Open),
        WM_RBUTTONUP => Some(TrayEvent::Menu),
        _ => None,
    }
}

/// The image of the icon file's 16×16 frame (the deepest, if several), as
/// `CreateIconFromResourceEx` takes it.
pub fn frame_16(ico: &[u8]) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let mut best: Option<(u16, &[u8])> = None;
    for i in 0..usize::from(u16_at(4)?) {
        let entry = 6 + 16 * i;
        let (w, h) = (*ico.get(entry)?, *ico.get(entry + 1)?);
        let bits = u16_at(entry + 6)?;
        let (size, offset) = (u32_at(entry + 8)? as usize, u32_at(entry + 12)? as usize);
        let image = ico.get(offset..offset.checked_add(size)?)?;
        if (w, h) == (16, 16) && best.is_none_or(|(b, _)| bits > b) {
            best = Some((bits, image));
        }
    }
    best.map(|(_, image)| image)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    Item {
        id: u32,
        label: String,
        checked: bool,
        enabled: bool,
    },
    Separator,
    Submenu {
        label: String,
        rows: Vec<Planned>,
    },
}

/// Menu rows as popup entries. Items are numbered from 1 in reading order, submenus
/// included; 0 is left for "dismissed".
pub fn menu_plan(rows: &[MenuRowView]) -> Vec<Planned> {
    fn plan(rows: &[MenuRowView], next: &mut u32) -> Vec<Planned> {
        rows.iter()
            .map(|row| match row {
                MenuRowView::Item {
                    label,
                    checked,
                    enabled,
                    ..
                } => {
                    *next += 1;
                    Planned::Item {
                        id: *next,
                        label: label.clone(),
                        checked: *checked,
                        enabled: *enabled,
                    }
                }
                MenuRowView::Separator => Planned::Separator,
                MenuRowView::Submenu { label, rows } => Planned::Submenu {
                    label: label.clone(),
                    rows: plan(rows, next),
                },
            })
            .collect()
    }
    plan(rows, &mut 0)
}

/// The command of the item `menu_plan` numbered `id`.
pub fn chosen(rows: &[MenuRowView], id: u32) -> Option<Command> {
    fn commands(rows: &[MenuRowView], out: &mut Vec<Command>) {
        for row in rows {
            match row {
                MenuRowView::Item { cmd, .. } => out.push(*cmd),
                MenuRowView::Separator => {}
                MenuRowView::Submenu { rows, .. } => commands(rows, out),
            }
        }
    }
    let mut all = Vec::new();
    commands(rows, &mut all);
    all.get((id as usize).checked_sub(1)?).copied()
}

pub struct Tray {
    hwnd: HWND,
    state: *mut State,
}

struct State {
    on: RefCell<Box<dyn FnMut(TrayEvent)>>,
    /// Events raised while the callback runs (a menu loop inside it pumps messages) wait here.
    queue: RefCell<VecDeque<TrayEvent>>,
    icon: HICON,
    added: Cell<bool>,
    taskbar_created: u32,
}

impl Tray {
    /// Makes the hidden window and loads the icon's 16×16 frame. The icon is not in the
    /// tray until `show`.
    pub fn create(ico: &[u8], on: impl FnMut(TrayEvent) + 'static) -> Result<Tray, Failure> {
        let frame = frame_16(ico)
            .ok_or_else(|| Failure::Other("제품 아이콘에 16×16 프레임이 없다".to_string()))?;
        register_class();
        // SAFETY: `frame` is a whole icon image; the icon is destroyed in `drop`, or here
        // when the window cannot be made. The state pointer is set before any message that
        // reads it can arrive from outside, and freed in `drop` after the window is gone.
        unsafe {
            let icon = CreateIconFromResourceEx(frame, true, 0x0003_0000, 16, 16, LR_DEFAULTCOLOR)
                .map_err(|e| Failure::Other(format!("트레이 아이콘을 읽지 못했다: {e}")))?;
            let hwnd = match CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("flex-dir tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = DestroyIcon(icon);
                    return Err(Failure::Other(format!("트레이 창을 만들지 못했다: {e}")));
                }
            };
            let state = Box::into_raw(Box::new(State {
                on: RefCell::new(Box::new(on)),
                queue: RefCell::new(VecDeque::new()),
                icon,
                added: Cell::new(false),
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            Ok(Tray { hwnd, state })
        }
    }

    /// Puts the icon in the notification area; after an Explorer restart it is put back.
    pub fn show(&self) -> Result<(), Failure> {
        // SAFETY: `state` lives as long as `self`.
        let state = unsafe { &*self.state };
        if add(self.hwnd, state.icon) {
            state.added.set(true);
            Ok(())
        } else {
            Err(Failure::Other("트레이 아이콘을 올리지 못했다".to_string()))
        }
    }

    /// Shows the menu at the cursor and waits for a choice; `None` when dismissed. Runs a
    /// modal loop: messages, the tray's own included, are dispatched meanwhile.
    pub fn popup(&self, rows: &[MenuRowView]) -> Option<Command> {
        // SAFETY: the menu is made and destroyed here; the window is ours.
        unsafe {
            let menu = build(&menu_plan(rows))?;
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // KB135788: without this a click outside does not close the menu; the WM_NULL
            // after lets the menu loop unwind fully.
            let _ = SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenuEx(
                menu,
                TPM_RETURNCMD.0 | TPM_RIGHTBUTTON.0,
                at.x,
                at.y,
                self.hwnd,
                None,
            )
            .0 as u32;
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            chosen(rows, id)
        }
    }

    /// The hidden window, as a number.
    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: `state` came from `Box::into_raw` in `create`; the window is destroyed
        // first, so no message reads it after it is freed.
        unsafe {
            let state = Box::from_raw(self.state);
            if state.added.get() {
                remove(self.hwnd);
            }
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
            let _ = DestroyIcon(state.icon);
        }
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn add(hwnd: HWND, icon: HICON) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = icon;
    for (slot, unit) in data.szTip.iter_mut().zip(TOOLTIP.encode_utf16()) {
        *slot = unit;
    }
    // SAFETY: `data` is a filled local structure with its size set.
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool()
}

fn remove(hwnd: HWND) {
    // SAFETY: as in `add`.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
}

/// # Safety
/// The returned menu is the caller's to destroy.
unsafe fn build(plan: &[Planned]) -> Option<HMENU> {
    // SAFETY: the menu is new; strings outlive each call; a failed submenu is destroyed.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for entry in plan {
            match entry {
                Planned::Item {
                    id,
                    label,
                    checked,
                    enabled,
                } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    let text = nul(label);
                    let _ = AppendMenuW(menu, flags, *id as usize, PCWSTR(text.as_ptr()));
                }
                Planned::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                Planned::Submenu { label, rows } => {
                    if let Some(sub) = build(rows) {
                        let text = nul(label);
                        if AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(text.as_ptr()))
                            .is_err()
                        {
                            let _ = DestroyMenu(sub);
                        }
                    }
                }
            }
        }
        Some(menu)
    }
}

fn nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: static class name and procedure; a failed registration shows as the
        // window creation failing.
        let _ = unsafe { RegisterClassW(&class) };
    });
}

impl State {
    fn emit(&self, event: TrayEvent) {
        self.queue.borrow_mut().push_back(event);
        let Ok(mut on) = self.on.try_borrow_mut() else {
            return;
        };
        loop {
            let next = self.queue.borrow_mut().pop_front();
            let Some(event) = next else {
                break;
            };
            // A panic must not unwind into the window procedure.
            let _ = catch_unwind(AssertUnwindSafe(|| on(event)));
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the user data is 0 or the `State` that `Tray` keeps alive while it is set.
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref() };
    if let Some(state) = state {
        if msg == CALLBACK {
            if let Some(event) = tray_event(lparam.0 as u32) {
                state.emit(event);
            }
            return LRESULT(0);
        }
        if msg == state.taskbar_created && state.added.get() {
            add(hwnd, state.icon);
            return LRESULT(0);
        }
    }
    // SAFETY: the arguments are the ones this procedure received.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
