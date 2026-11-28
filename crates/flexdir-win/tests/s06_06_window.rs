//! Spec 05 창 동작 and 06 §6–§7, §10.3: the window subclass and what the OS gives the
//! window. Rules are tables; the subclass runs on a hidden window on a desktop of its own.
#![cfg(windows)]

#[path = "common/desktop.rs"]
mod desktop;
#[path = "common/hidden_window.rs"]
mod hidden_window;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use flexdir_core::command::{Chord, Mods, Vk};
use flexdir_core::layout::{fit_onscreen, ScreenRect};
use flexdir_win::window::{self, Chrome, Event, Hit, Hooks, Shown};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsIconic, IsWindowVisible, SendMessageW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, HTMAXBUTTON, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_SHOWMINNOACTIVE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_KEYDOWN, WM_NCHITTEST,
    WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_SYSKEYDOWN,
    WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use desktop::Desktop;

const LIMIT: Duration = Duration::from_secs(20);

fn r(x: i32, y: i32, w: i32, h: i32) -> ScreenRect {
    ScreenRect { x, y, w, h }
}

/// 1000×700 window, resize border 8, title bar: a tool button near the left, the three
/// caption buttons (46 wide) at the right.
fn chrome(caption_height: i32) -> Chrome {
    Chrome {
        caption_height,
        max_button: Some(r(908, 0, 46, 32)),
        interactive: vec![r(40, 0, 40, 32), r(862, 0, 46, 32), r(954, 0, 46, 32)],
    }
}

#[rustfmt::skip]
const HITS: &[((i32, i32), i32, Hit)] = &[
    ((500, 20), 32, Hit::Caption),
    ((500, 3), 32, Hit::Top),
    ((3, 3), 32, Hit::TopLeft),
    ((996, 696), 32, Hit::BottomRight),
    ((3, 696), 32, Hit::BottomLeft),
    ((500, 696), 32, Hit::Bottom),
    ((3, 300), 32, Hit::Left),
    ((996, 300), 32, Hit::Right),
    ((500, 300), 32, Hit::Client),
    // A side edge beside the caption resizes sideways, not diagonally.
    ((3, 20), 32, Hit::Left),
    // Buttons win over the resize border, as WindowChrome's opt-out comes first.
    ((996, 3), 32, Hit::Client),
    ((60, 20), 32, Hit::Client),
    ((880, 20), 32, Hit::Client),
    // The maximize button answers HTMAXBUTTON, so Windows 11 offers its snap layouts.
    ((930, 20), 32, Hit::MaxButton),
    ((930, 3), 32, Hit::MaxButton),
    // The caption band starts below the top border: 8 + 32.
    ((500, 39), 32, Hit::Caption),
    ((500, 40), 32, Hit::Client),
    // Maximized, the band grows by the top overflow (core `maximized_frame`).
    ((500, 47), 40, Hit::Caption),
    ((500, 48), 40, Hit::Client),
    // Derived from code: a point outside every band is client.
    ((-5, 300), 32, Hit::Client),
];

#[test]
fn s05_window_hit_test() {
    for &(point, caption, hit) in HITS {
        assert_eq!(
            window::hit_test(point, (1000, 700), (8, 8), &chrome(caption)),
            hit,
            "{point:?} caption {caption}"
        );
    }
}

#[rustfmt::skip]
const TOGGLES: &[(Shown, Shown)] = &[
    (Shown::Maximized, Shown::Normal),
    (Shown::Normal, Shown::Maximized),
    // Not back to normal: a window brought back from the tray must not fold again.
    (Shown::Minimized, Shown::Maximized),
];

#[test]
fn s05_window_maximize_button_toggles() {
    for &(now, next) in TOGGLES {
        assert_eq!(window::toggled(now), next, "{now:?}");
    }
}

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
};
/// lParam bit 29: Alt was down for this WM_SYSKEYDOWN.
const CONTEXT: isize = 1 << 29;

/// (message, wParam, lParam, modifiers held).
type KeyMessage = (u32, usize, isize, Mods);

#[rustfmt::skip]
const KEYS: &[(KeyMessage, Option<(u16, Mods)>)] = &[
    ((WM_KEYDOWN, 0x74, 0, NONE), Some((0x74, NONE))),
    ((WM_KEYDOWN, 0x4C, 0, CTRL), Some((0x4C, CTRL))),
    ((WM_SYSKEYDOWN, 0x44, CONTEXT, NONE), Some((0x44, ALT))),
    ((WM_SYSKEYDOWN, 0x25, CONTEXT, ALT), Some((0x25, ALT))),
    // F10 comes as a system key without Alt.
    ((WM_SYSKEYDOWN, 0x79, 0, NONE), Some((0x79, NONE))),
    ((0x0101, 0x74, 0, NONE), None),
    ((0x0102, 0x41, 0, NONE), None),
];

#[test]
fn s05_window_key_messages_to_chords() {
    for &((msg, wparam, lparam, held), chord) in KEYS {
        assert_eq!(
            window::key_chord(msg, wparam, lparam, held),
            chord.map(|(vk, mods)| Chord { vk: Vk(vk), mods }),
            "{msg:#x} {wparam:#x}"
        );
    }
}

#[test]
fn s05_window_theme_change_is_read_only_for_its_message() {
    let named = |name: &'static str| move || Some(name.to_string());
    assert!(window::is_immersive_color_change(
        0x001A,
        named("ImmersiveColorSet")
    ));
    assert!(!window::is_immersive_color_change(
        0x001A,
        named("WindowMetrics")
    ));
    assert!(!window::is_immersive_color_change(0x001A, || None));
    // Any other message's lParam is not a string: reading it would crash.
    assert!(!window::is_immersive_color_change(
        0x0200,
        || -> Option<String> {
            panic!("read the lParam of a message that is not WM_SETTINGCHANGE")
        }
    ));
}

#[rustfmt::skip]
const WORKSPACE: &[(ScreenRect, (i32, i32), ScreenRect)] = &[
    (ScreenRect { x: 10, y: 20, w: 900, h: 600 }, (0, 0), ScreenRect { x: 10, y: 20, w: 900, h: 600 }),
    // Taskbar on top, 48 high: workspace y 0 is screen y 48.
    (ScreenRect { x: 10, y: 20, w: 900, h: 600 }, (0, 48), ScreenRect { x: 10, y: 68, w: 900, h: 600 }),
    // Taskbar on the left, 60 wide.
    (ScreenRect { x: -5, y: 0, w: 800, h: 500 }, (60, 0), ScreenRect { x: 55, y: 0, w: 800, h: 500 }),
];

#[test]
fn s06_06_3_placement_workspace_and_screen() {
    for &(workspace, offset, screen) in WORKSPACE {
        assert_eq!(
            window::workspace_to_screen(workspace, offset),
            screen,
            "{offset:?}"
        );
        assert_eq!(
            window::screen_to_workspace(screen, offset),
            workspace,
            "{offset:?}"
        );
    }
}

fn primary_work_area() -> ScreenRect {
    let mut work = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes one RECT into `work`.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .expect("read the work area");
    r(
        work.left,
        work.top,
        work.right - work.left,
        work.bottom - work.top,
    )
}

fn rect_of(w: &hidden_window::Window) -> ScreenRect {
    let mut rect = RECT::default();
    // SAFETY: our own window; the out pointer is a local.
    unsafe { GetWindowRect(w.hwnd(), &mut rect) }.unwrap();
    r(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    )
}

/// What the subclass told its hooks, in order; the session's end as `None`.
type Seen = Rc<RefCell<Vec<Option<Event>>>>;

fn hooked(w: &hidden_window::Window, caption: i32) -> Seen {
    let seen: Seen = Rc::default();
    let (events, session) = (seen.clone(), seen.clone());
    window::attach(
        w.0,
        Hooks {
            chrome: Box::new(move || chrome(caption)),
            event: Box::new(move |e| events.borrow_mut().push(Some(e))),
            session_ending: Box::new(move || session.borrow_mut().push(None)),
        },
    )
    .expect("attach the subclass");
    seen
}

fn send(w: &hidden_window::Window, msg: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: a message to our own window on this thread; pointer arguments outlive it.
    unsafe { SendMessageW(w.hwnd(), msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
}

#[test]
fn s05_window_subclass_reports_theme_keys_and_session_end() {
    let desk = Desktop::new("subclass");
    let seen = desk.on(LIMIT, || {
        let w = hidden_window::Window::new(100, 100, 1000, 700);
        let seen = hooked(&w, 32);
        let name = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let immersive = name("ImmersiveColorSet");
        let metrics = name("WindowMetrics");
        send(&w, WM_SETTINGCHANGE, 0, immersive.as_ptr() as isize);
        send(&w, WM_SETTINGCHANGE, 0, metrics.as_ptr() as isize);
        send(&w, WM_SETTINGCHANGE, 0, 0);
        send(&w, WM_KEYDOWN, 0x74, 0);
        send(&w, WM_SYSKEYDOWN, 0x44, CONTEXT);
        let answer = send(&w, WM_QUERYENDSESSION, 0, 0);
        let events = seen.borrow().clone();
        (events, answer)
    });
    let (events, answer) = seen;
    assert_eq!(answer, 1, "the session end is never refused");
    assert_eq!(
        events,
        [
            Some(Event::ThemeChanged),
            Some(Event::Key(Chord {
                vk: Vk(0x74),
                mods: NONE
            })),
            Some(Event::Key(Chord {
                vk: Vk(0x44),
                mods: ALT
            })),
            None,
        ]
    );
}

#[test]
fn s06_10_3_the_session_end_is_heard_before_it_is_answered_inside_another_event() {
    let desk = Desktop::new("session-nested");
    let order = desk.on(LIMIT, || {
        let w = hidden_window::Window::new(100, 100, 1000, 700);
        let order: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let (log, heard, hwnd) = (order.clone(), order.clone(), w.0);
        let hooks = Hooks {
            chrome: Box::new(|| chrome(32)),
            // What a menu's modal loop does while the key that opened it is still handled.
            event: Box::new(move |e| {
                if let Event::Key(_) = e {
                    // SAFETY: a message with no pointers to our own window on this thread.
                    unsafe {
                        SendMessageW(HWND(hwnd as *mut _), WM_QUERYENDSESSION, None, None);
                    }
                    log.borrow_mut().push("answered");
                }
            }),
            session_ending: Box::new(move || heard.borrow_mut().push("heard")),
        };
        window::attach(w.0, hooks).expect("attach the subclass");
        send(&w, WM_KEYDOWN, 0x74, 0);
        let order = order.borrow().clone();
        order
    });
    assert_eq!(order, ["heard", "answered"]);
}

#[test]
fn s05_window_subclass_answers_hit_tests_and_takes_the_maximize_click() {
    let desk = Desktop::new("hittest");
    let (codes, events, swallowed) = desk.on(LIMIT, || {
        let w = hidden_window::Window::new(100, 200, 1000, 700);
        let seen = hooked(&w, 32);
        let at = |x: i32, y: i32| (((y as u16 as u32) << 16) | x as u16 as u32) as isize;
        let codes = [
            send(&w, WM_NCHITTEST, 0, at(600, 220)),
            send(&w, WM_NCHITTEST, 0, at(1030, 220)),
            send(&w, WM_NCHITTEST, 0, at(600, 500)),
        ];
        let down = send(&w, WM_NCLBUTTONDOWN, HTMAXBUTTON as usize, at(1030, 220));
        let up = send(&w, WM_NCLBUTTONUP, HTMAXBUTTON as usize, at(1030, 220));
        let events = seen.borrow().clone();
        (codes, events, (down, up))
    });
    assert_eq!(
        codes,
        [
            Hit::Caption.code(),
            Hit::MaxButton.code(),
            Hit::Client.code()
        ]
    );
    assert_eq!(swallowed, (0, 0));
    assert!(events.contains(&Some(Event::MaxButtonClick)), "{events:?}");
}

/// `WM_XBUTTONDOWN`'s wParam: which extra button, in the high word.
const XBUTTON1: usize = 1 << 16;
const XBUTTON2: usize = 2 << 16;

#[test]
fn s05_window_subclass_takes_the_mouse_back_and_forward_buttons() {
    let desk = Desktop::new("xbuttons");
    let (events, answers) = desk.on(LIMIT, || {
        let w = hidden_window::Window::new(100, 200, 1000, 700);
        let seen = hooked(&w, 32);
        // Client coordinates, unlike the hit test's.
        let at = |x: i32, y: i32| (((y as u16 as u32) << 16) | x as u16 as u32) as isize;
        let answers = [
            send(&w, WM_XBUTTONDOWN, XBUTTON1, at(300, 250)),
            send(&w, WM_XBUTTONUP, XBUTTON1, at(300, 250)),
            send(&w, WM_XBUTTONDOWN, XBUTTON2, at(-4, 20)),
            send(&w, WM_XBUTTONUP, XBUTTON2, at(-4, 20)),
        ];
        let events = seen.borrow().clone();
        (events, answers)
    });
    // TRUE: the press and its release end here, so nothing behind the subclass sees a
    // button of which it would make a second step back.
    assert_eq!(answers, [1, 1, 1, 1]);
    assert_eq!(
        events,
        [
            Some(Event::NavButton {
                at: (300, 250),
                forward: false
            }),
            Some(Event::NavButton {
                at: (-4, 20),
                forward: true
            }),
        ]
    );
}

#[test]
fn s05_window_hit_test_is_measured_from_the_client_area() {
    let desk = Desktop::new("hittest-inset");
    let (codes, inset) = desk.on(LIMIT, || {
        let w = hidden_window::Window::framed(100, 200, 1100, 800);
        let _seen = hooked(&w, 32);
        let (client, _) = window::frame_metrics(w.0).expect("metrics");
        let window = rect_of(&w);
        let at = |x: i32, y: i32| {
            let (x, y) = (client.x + x, client.y + y);
            (((y as u16 as u32) << 16) | x as u16 as u32) as isize
        };
        let codes = [
            send(&w, WM_NCHITTEST, 0, at(930, 20)),
            send(&w, WM_NCHITTEST, 0, at(500, 20)),
            send(&w, WM_NCHITTEST, 0, at(60, 20)),
        ];
        (codes, (client.x - window.x, client.y - window.y))
    });
    assert!(
        inset.0 > 0 && inset.1 > 0,
        "the client area is inset: {inset:?}"
    );
    assert_eq!(
        codes,
        [
            Hit::MaxButton.code(),
            Hit::Caption.code(),
            Hit::Client.code()
        ]
    );
}

#[test]
fn s06_07_present_shows_without_restoring_a_minimized_window() {
    let desk = Desktop::new("present");
    let (shown, still_minimized) = desk.on(LIMIT, || {
        let hidden = hidden_window::Window::new(100, 100, 400, 300);
        window::present(hidden.0);
        // SAFETY: our own windows on this thread.
        let shown = unsafe { IsWindowVisible(hidden.hwnd()) }.as_bool();
        let minimized = hidden_window::Window::new(100, 100, 400, 300);
        unsafe {
            let _ = ShowWindow(minimized.hwnd(), SW_SHOWMINNOACTIVE);
        }
        window::present(minimized.0);
        (shown, unsafe { IsIconic(minimized.hwnd()) }.as_bool())
    });
    assert!(shown);
    // B-13: activation does not un-minimize.
    assert!(still_minimized);
}

#[test]
fn s06_06_5_an_offscreen_window_comes_to_the_primary_work_area() {
    let desk = Desktop::new("onscreen");
    let work = primary_work_area();
    let (moved, rect, kept, kept_rect) = desk.on(LIMIT, move || {
        let lost = hidden_window::Window::new(-30000, -30000, 800, 600);
        let moved = window::bring_onscreen(lost.0);
        let on = hidden_window::Window::new(work.x, work.y, 400, 300);
        let kept = window::bring_onscreen(on.0);
        (moved, rect_of(&lost), kept, rect_of(&on))
    });
    assert!(moved);
    assert_eq!(rect, fit_onscreen(r(-30000, -30000, 800, 600), work));
    assert!(!kept);
    assert_eq!(kept_rect, r(work.x, work.y, 400, 300));
}

#[test]
fn s06_06_3_placement_round_trips_in_screen_pixels() {
    let desk = Desktop::new("placement");
    let work = primary_work_area();
    let (read, applied) = desk.on(LIMIT, move || {
        let w = hidden_window::Window::new(0, 0, 100, 100);
        // SAFETY: our own window on this thread.
        unsafe {
            SetWindowPos(
                w.hwnd(),
                None,
                work.x + 30,
                work.y + 40,
                800,
                600,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .unwrap();
        let read = window::placement(w.0).expect("placement");
        window::apply_placement(w.0, r(work.x + 50, work.y + 60, 900, 640), false);
        (read, rect_of(&w))
    });
    assert_eq!(read.normal, r(work.x + 30, work.y + 40, 800, 600));
    assert_eq!(read.shown, Shown::Normal);
    assert_eq!(applied, r(work.x + 50, work.y + 60, 900, 640));
}

#[test]
fn s05_window_frame_metrics_are_the_content_and_its_monitors_work_area() {
    let desk = Desktop::new("frame");
    let work = primary_work_area();
    let (content, area) = desk.on(LIMIT, move || {
        let w = hidden_window::Window::new(work.x + 10, work.y + 10, 640, 480);
        window::frame_metrics(w.0).expect("metrics")
    });
    assert_eq!(content, r(work.x + 10, work.y + 10, 640, 480));
    assert_eq!(area, work);
}

#[test]
fn s05_window_resize_border_is_positive() {
    let desk = Desktop::new("border");
    let (x, y) = desk.on(LIMIT, || {
        let w = hidden_window::Window::new(0, 0, 100, 100);
        window::resize_border(w.0)
    });
    assert!(x > 0 && y > 0, "{x} {y}");
}
