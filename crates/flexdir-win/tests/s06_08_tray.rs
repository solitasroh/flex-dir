//! Spec 06 §8: the tray icon's window, its mouse callbacks and its menu. The window is made
//! hidden on a desktop of its own and the icon is never added: an icon left behind by a
//! killed test would stay in the user's notification area.
#![cfg(windows)]

#[path = "common/desktop.rs"]
mod desktop;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use flexdir_core::command::Command;
use flexdir_core::view::MenuRowView;
use flexdir_win::tray::{self, Tray, TrayEvent};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, PeekMessageW, PostMessageW, RegisterWindowMessageW, MSG,
    PM_REMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_RBUTTONDBLCLK,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use desktop::Desktop;

const ICO: &[u8] = include_bytes!("../../../assets/flex-dir.ico");
const LIMIT: Duration = Duration::from_secs(20);

#[test]
fn s06_08_tooltip() {
    assert_eq!(tray::TOOLTIP, "flex-dir");
}

#[test]
fn s06_08_icon_is_the_16_pixel_frame() {
    // assets/flex-dir.ico: 16, 32, 48 and 256 frames; the 16 one is 1128 bytes at 70.
    assert_eq!(tray::frame_16(ICO), Some(&ICO[70..70 + 1128]));
    assert_eq!(tray::frame_16(b"not an icon"), None);
    assert_eq!(tray::frame_16(&ICO[..20]), None);
}

/// What NotifyIcon raises for each callback message, measured with `tools/tray-probe` (at tag v1.0.1).
#[rustfmt::skip]
const MOUSE: &[(u32, Option<TrayEvent>)] = &[
    (WM_LBUTTONDBLCLK, Some(TrayEvent::Open)),
    (WM_RBUTTONDBLCLK, Some(TrayEvent::Open)),
    (WM_MBUTTONDBLCLK, Some(TrayEvent::Open)),
    (WM_RBUTTONUP, Some(TrayEvent::Menu)),
    // A single left click does nothing.
    (WM_LBUTTONDOWN, None),
    (WM_LBUTTONUP, None),
    (WM_RBUTTONDOWN, None),
];

#[test]
fn s06_08_mouse_messages() {
    for &(msg, event) in MOUSE {
        assert_eq!(tray::tray_event(msg), event, "{msg:#x}");
    }
}

fn item(cmd: Command, label: &str) -> MenuRowView {
    MenuRowView::Item {
        cmd,
        label: label.to_string(),
        checked: false,
        enabled: true,
        image: None,
    }
}

fn tray_rows() -> Vec<MenuRowView> {
    vec![
        item(Command::OpenWindow, "창 열기"),
        MenuRowView::Separator,
        item(Command::Quit, "완전 종료"),
    ]
}

#[test]
fn s06_08_menu_rows_become_ids_and_back() {
    let rows = tray_rows();
    assert_eq!(
        tray::menu_plan(&rows),
        [
            tray::Planned::Item {
                id: 1,
                label: "창 열기".to_string(),
                checked: false,
                enabled: true
            },
            tray::Planned::Separator,
            tray::Planned::Item {
                id: 2,
                label: "완전 종료".to_string(),
                checked: false,
                enabled: true
            },
        ]
    );
    assert_eq!(tray::chosen(&rows, 1), Some(Command::OpenWindow));
    assert_eq!(tray::chosen(&rows, 2), Some(Command::Quit));
    // 0 is TrackPopupMenuEx's "dismissed".
    assert_eq!(tray::chosen(&rows, 0), None);
    assert_eq!(tray::chosen(&rows, 3), None);
}

#[test]
fn s06_08_the_test_desktop_has_no_taskbar() {
    // Shell_NotifyIcon finds the taskbar window on the caller's desktop; with none there an
    // added icon could not reach the user's tray. Even so no test adds one.
    let desk = Desktop::new("no-taskbar");
    let found = desk.on(LIMIT, || {
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_ok()
    });
    assert!(!found);
}

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own queue; every message goes to its window procedure.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

#[test]
fn s06_08_callbacks_arrive_from_the_hidden_window() {
    let desk = Desktop::new("tray");
    let events = desk.on(LIMIT, || {
        let seen: Rc<RefCell<Vec<TrayEvent>>> = Rc::default();
        let sink = seen.clone();
        let tray = Tray::create(ICO, move |e| sink.borrow_mut().push(e)).expect("create");
        let hwnd = HWND(tray.hwnd() as *mut _);
        let post = |msg: u32, wparam: usize, lparam: isize| {
            // SAFETY: a posted message with no pointers to our own window.
            unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wparam), LPARAM(lparam)) }.unwrap();
        };
        for mouse in [WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP] {
            post(tray::CALLBACK, 1, mouse as isize);
        }
        // Explorer restarting: the icon was never added, so there is nothing to put back.
        // SAFETY: a constant NUL-terminated name.
        let restarted = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        post(restarted, 0, 0);
        pump();
        let events = seen.borrow().clone();
        drop(tray);
        events
    });
    assert_eq!(events, [TrayEvent::Open, TrayEvent::Menu]);
}

#[test]
fn s06_08_a_broken_icon_is_refused() {
    let desk = Desktop::new("tray-bad-icon");
    let refused = desk.on(LIMIT, || Tray::create(b"nope", |_| {}).is_err());
    assert!(refused);
}
