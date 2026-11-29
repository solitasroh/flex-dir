//! What the main window needs from Win32 beyond Slint. Spec 05 창 동작, 06 §6–§7, §10.3.
//!
//! A subclass answers `WM_NCHITTEST` for the self-drawn title bar (resize edges, the caption
//! band, `HTMAXBUTTON` for Windows 11 snap layouts) and reports theme changes, virtual keys,
//! the mouse's back and forward buttons, the session end and placement changes to the
//! caller's callbacks, which run on the window's own (UI) thread. It also puts a maximized
//! window that changed scale at the rectangle the OS suggests. The rules (point to hit code, key message to chord, the maximize toggle,
//! workspace to screen) are pure functions. Window handles cross as `isize`.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MonitorFromWindow,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU,
    VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    IsIconic, IsWindowVisible, IsZoomed, LoadImageW, SendMessageW, SetForegroundWindow,
    SetWindowPlacement, SetWindowPos, ShowWindow, GWLP_HINSTANCE, GWL_EXSTYLE, HTMAXBUTTON,
    ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, SM_CXDRAG, SM_CXICON, SM_CXPADDEDBORDER,
    SM_CXSIZEFRAME, SM_CXSMICON, SM_CYDRAG, SM_CYSIZEFRAME, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE,
    WA_INACTIVE, WINDOWPLACEMENT, WINDOWPOS, WM_ACTIVATE, WM_DPICHANGED, WM_ENDSESSION, WM_KEYDOWN,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_QUERYENDSESSION, WM_SETICON, WM_SETTINGCHANGE,
    WM_SYSKEYDOWN, WM_WINDOWPOSCHANGED, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WM_XBUTTONUP,
    WS_EX_TOOLWINDOW, XBUTTON1, XBUTTON2,
};

use flexdir_core::command::{Chord, Mods, Vk};
use flexdir_core::layout::{fit_onscreen, ScreenRect};

use crate::Failure;

/// The title bar as the hit test sees it, in physical pixels from the client area's
/// top-left: where the UI draws. A maximized borderless window's client area is inset
/// from its window rectangle, so the window rectangle is not that origin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chrome {
    /// The caption band's height below the top resize border: 32, plus the top overflow
    /// when maximized (`flexdir_core::layout::maximized_frame`), scaled to physical pixels.
    /// A maximized window has no resize border, so its band starts at the top.
    pub caption_height: i32,
    pub max_button: Option<ScreenRect>,
    /// Buttons and other controls on the title bar: they stay client so they can be pressed.
    pub interactive: Vec<ScreenRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Client,
    Caption,
    MaxButton,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Hit {
    /// The `HT*` value `WM_NCHITTEST` answers.
    pub fn code(self) -> isize {
        match self {
            Hit::Client => 1,
            Hit::Caption => 2,
            Hit::MaxButton => 9,
            Hit::Left => 10,
            Hit::Right => 11,
            Hit::Top => 12,
            Hit::TopLeft => 13,
            Hit::TopRight => 14,
            Hit::Bottom => 15,
            Hit::BottomLeft => 16,
            Hit::BottomRight => 17,
        }
    }
}

/// WPF `WindowChrome`'s hit test, plus the maximize button: controls opt out first; then a
/// 3×3 grid of resize border and caption band (the band runs from the top edge to
/// `border + caption_height`). Beside the caption a side edge resizes sideways, and the
/// top row between the corners is caption except on the top border itself.
pub fn hit_test(point: (i32, i32), size: (i32, i32), border: (i32, i32), chrome: &Chrome) -> Hit {
    const GRID: [[Hit; 3]; 3] = [
        [Hit::TopLeft, Hit::Top, Hit::TopRight],
        [Hit::Left, Hit::Client, Hit::Right],
        [Hit::BottomLeft, Hit::Bottom, Hit::BottomRight],
    ];
    let (x, y) = point;
    let inside = |r: &ScreenRect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
    if chrome.max_button.as_ref().is_some_and(inside) {
        return Hit::MaxButton;
    }
    if chrome.interactive.iter().any(inside) {
        return Hit::Client;
    }
    let ((w, h), (bx, by)) = (size, border);
    let mut row = 1;
    let mut on_border = false;
    if y >= 0 && y < by + chrome.caption_height {
        on_border = y < by;
        row = 0;
    } else if y < h && y >= h - by {
        row = 2;
    }
    let col = if x >= 0 && x < bx {
        0
    } else if x < w && x >= w - bx {
        2
    } else {
        1
    };
    if row == 0 && col != 1 && !on_border {
        row = 1;
    }
    match GRID[row][col] {
        Hit::Top if !on_border => Hit::Caption,
        hit => hit,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Normal,
    Maximized,
    Minimized,
}

/// The maximize button: maximized goes back to normal, anything else maximizes.
pub fn toggled(now: Shown) -> Shown {
    match now {
        Shown::Maximized => Shown::Normal,
        Shown::Normal | Shown::Minimized => Shown::Maximized,
    }
}

/// `WM_KEYDOWN`/`WM_SYSKEYDOWN` as a chord; `held` is the modifier state when it arrived.
/// For a system key, lParam bit 29 says Alt was down (F10 comes without it).
pub fn key_chord(msg: u32, wparam: usize, lparam: isize, held: Mods) -> Option<Chord> {
    let alt = match msg {
        WM_KEYDOWN => held.alt,
        WM_SYSKEYDOWN => held.alt || lparam & (1 << 29) != 0,
        _ => return None,
    };
    Some(Chord {
        vk: Vk(wparam as u16),
        mods: Mods { alt, ..held },
    })
}

/// The light/dark switch broadcast. The name is read only once the message is known to be
/// `WM_SETTINGCHANGE`: any other message's lParam is not a string pointer.
pub fn is_immersive_color_change(msg: u32, name: impl FnOnce() -> Option<String>) -> bool {
    msg == WM_SETTINGCHANGE && name().as_deref() == Some("ImmersiveColorSet")
}

/// `WINDOWPLACEMENT` rectangles of a top-level window are in workspace coordinates: the
/// origin is the work area's corner, which differs from the screen's with a top or left
/// taskbar. `offset` is that corner minus the monitor's.
pub fn workspace_to_screen(r: ScreenRect, offset: (i32, i32)) -> ScreenRect {
    ScreenRect {
        x: r.x + offset.0,
        y: r.y + offset.1,
        ..r
    }
}

pub fn screen_to_workspace(r: ScreenRect, offset: (i32, i32)) -> ScreenRect {
    ScreenRect {
        x: r.x - offset.0,
        y: r.y - offset.1,
        ..r
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Where the window is when neither maximized nor minimized, in screen pixels; kept
    /// while it is maximized or minimized.
    pub normal: ScreenRect,
    pub shown: Shown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Key(Chord),
    /// `WM_SETTINGCHANGE` "ImmersiveColorSet": read the theme again.
    ThemeChanged,
    SessionEnded {
        ending: bool,
    },
    /// Moved, resized, maximized, minimized or restored.
    PlacementChanged,
    Deactivated,
    MaxButtonHover(bool),
    /// The maximize button was clicked; the OS does nothing on its own (see `toggle_maximized`).
    MaxButtonClick,
    /// A mouse back (`XBUTTON1`) or forward (`XBUTTON2`) button went down at a point of the
    /// client area, in physical pixels. The press and its release are not passed on.
    NavButton {
        at: (i32, i32),
        forward: bool,
    },
}

pub struct Hooks {
    /// Asked on every hit test.
    pub chrome: Box<dyn FnMut() -> Chrome>,
    pub event: Box<dyn FnMut(Event)>,
    /// `WM_QUERYENDSESSION`: logoff or restart, the last chance to save. Runs before the
    /// answer, which always lets the session end. Not an `Event`: those wait while `event`
    /// is running, and a menu's loop inside it would let the session end unheard.
    pub session_ending: Box<dyn Fn()>,
}

const SUBCLASS_ID: usize = 0x666C_6578;

/// Subclasses `hwnd` until it is destroyed. Call on the window's thread.
pub fn attach(hwnd: isize, hooks: Hooks) -> Result<(), Failure> {
    let state = Box::into_raw(Box::new(State {
        chrome: RefCell::new(hooks.chrome),
        last_chrome: RefCell::new(Chrome::default()),
        event: RefCell::new(hooks.event),
        session_ending: hooks.session_ending,
        queue: RefCell::new(VecDeque::new()),
        hovering: Cell::new(false),
    }));
    // SAFETY: `state` is freed by the subclass at WM_NCDESTROY, or here when the subclass
    // could not be set.
    unsafe {
        if SetWindowSubclass(hwnd_of(hwnd), Some(subclass), SUBCLASS_ID, state as usize).as_bool() {
            Ok(())
        } else {
            drop(Box::from_raw(state));
            Err(Failure::Other("창 서브클래스를 걸지 못했다".to_string()))
        }
    }
}

/// `Show()` then `Activate()`, as activation does: a hidden window is shown in the state it
/// was hidden in; a minimized one is not restored (B-13).
pub fn present(hwnd: isize) {
    let hwnd = hwnd_of(hwnd);
    // SAFETY: calls on a window handle with no pointers.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// The maximize button's action on the window.
pub fn toggle_maximized(hwnd: isize) {
    let hwnd = hwnd_of(hwnd);
    let command = match toggled(shown(hwnd)) {
        Shown::Maximized => SW_MAXIMIZE,
        Shown::Normal | Shown::Minimized => SW_RESTORE,
    };
    // SAFETY: a window handle and a show command.
    let _ = unsafe { ShowWindow(hwnd, command) };
}

/// A window touching no monitor is moved into the primary monitor's work area
/// (`flexdir_core::layout::fit_onscreen`), in physical pixels; true when it moved. The OS
/// answers "touches a monitor", not the bounding box: an L-shaped layout has holes.
pub fn bring_onscreen(hwnd: isize) -> bool {
    let hwnd = hwnd_of(hwnd);
    let Some(rect) = window_rect(hwnd) else {
        return false;
    };
    // SAFETY: plain calls with values and a local out structure.
    unsafe {
        if !MonitorFromRect(&to_rect(rect), MONITOR_DEFAULTTONULL).is_invalid() {
            return false;
        }
        let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let Some((_, work)) = monitor_areas(primary) else {
            return false;
        };
        let fit = fit_onscreen(rect, work);
        SetWindowPos(
            hwnd,
            None,
            fit.x,
            fit.y,
            fit.w,
            fit.h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

/// The normal rectangle in screen pixels and the state now.
pub fn placement(hwnd: isize) -> Option<Placement> {
    let hwnd = hwnd_of(hwnd);
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: `wp` is a local with its length set.
    unsafe { GetWindowPlacement(hwnd, &mut wp) }.ok()?;
    Some(Placement {
        normal: workspace_to_screen(from_rect(wp.rcNormalPosition), workspace_offset(hwnd)),
        shown: shown(hwnd),
    })
}

/// Sets the normal rectangle (screen pixels). A hidden window stays hidden and normal: a
/// window maximized before it was ever shown maximizes on the primary monitor and loses
/// the saved spot, so the caller maximizes it again once it is up. A visible window takes
/// `maximized` at once.
pub fn apply_placement(hwnd: isize, normal: ScreenRect, maximized: bool) {
    let hwnd = hwnd_of(hwnd);
    // SAFETY: a window handle and a local structure with its length set.
    unsafe {
        let command = if !IsWindowVisible(hwnd).as_bool() {
            SW_HIDE
        } else if maximized {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNOACTIVATE
        };
        let wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: command.0 as u32,
            rcNormalPosition: to_rect(screen_to_workspace(normal, workspace_offset(hwnd))),
            ..Default::default()
        };
        let _ = SetWindowPlacement(hwnd, &wp);
    }
}

/// The client area on screen and the work area of the window's nearest monitor, in
/// physical pixels: what the maximized margin is measured from. The client area, not the
/// window rectangle, because how much of the window frame the client covers is the window
/// system's business (WPF's chrome covered all of it).
pub fn frame_metrics(hwnd: isize) -> Option<(ScreenRect, ScreenRect)> {
    let hwnd = hwnd_of(hwnd);
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: locals as out pointers on our window.
    unsafe {
        GetClientRect(hwnd, &mut client).ok()?;
        ClientToScreen(hwnd, &mut origin).ok().ok()?;
        let (_, work) = monitor_areas(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))?;
        Some((
            ScreenRect {
                x: origin.x,
                y: origin.y,
                w: client.right - client.left,
                h: client.bottom - client.top,
            },
            work,
        ))
    }
}

/// Resize border thickness at the window's DPI: frame plus padded border, the width WPF's
/// default `ResizeBorderThickness` gives.
pub fn resize_border(hwnd: isize) -> (i32, i32) {
    // SAFETY: plain metric queries.
    unsafe {
        let dpi = GetDpiForWindow(hwnd_of(hwnd));
        let padded = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + padded,
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + padded,
        )
    }
}

/// How far a pressed pointer moves before it drags (`SM_CXDRAG`, `SM_CYDRAG`): pixels of
/// the screen, the same number at every scale.
pub fn drag_distance() -> (i32, i32) {
    // SAFETY: both calls read a system setting and take no pointers.
    unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) }
}

/// The executable's icon resource, the first one the build put there: a resource number in
/// the place of a name, not an address.
const EXE_ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

/// Gives the window the icon of the executable that made it, in the taskbar's size and the
/// title bar's. A window whose class was registered without an icon shows the system's
/// stock one in the taskbar and in Alt+Tab instead. Nothing changes when the executable
/// carries no icon.
pub fn set_icon_from_exe(hwnd: isize) {
    let hwnd = hwnd_of(hwnd);
    // SAFETY: the module that made the window outlives it; a shared icon is the system's
    // to free; the messages carry the icon's handle and no pointer.
    unsafe {
        let module = HINSTANCE(GetWindowLongPtrW(hwnd, GWLP_HINSTANCE) as *mut _);
        let dpi = GetDpiForWindow(hwnd);
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let side = GetSystemMetricsForDpi(metric, dpi);
            let loaded = LoadImageW(Some(module), EXE_ICON, IMAGE_ICON, side, side, LR_SHARED);
            if let Ok(icon) = loaded {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(which as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}

fn hwnd_of(h: isize) -> HWND {
    HWND(h as *mut _)
}

fn shown(hwnd: HWND) -> Shown {
    // SAFETY: state queries on a window handle.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            Shown::Minimized
        } else if IsZoomed(hwnd).as_bool() {
            Shown::Maximized
        } else {
            Shown::Normal
        }
    }
}

fn from_rect(r: RECT) -> ScreenRect {
    ScreenRect {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}

fn to_rect(r: ScreenRect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

fn window_rect(hwnd: HWND) -> Option<ScreenRect> {
    let mut rect = RECT::default();
    // SAFETY: a local out pointer.
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(from_rect(rect))
}

/// (monitor, work area) of a monitor.
fn monitor_areas(monitor: HMONITOR) -> Option<(ScreenRect, ScreenRect)> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a local with its size set.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then(|| (from_rect(info.rcMonitor), from_rect(info.rcWork)))
}

/// Workspace origin of the window's monitor relative to the screen; none for a tool window,
/// whose placement is in screen coordinates.
fn workspace_offset(hwnd: HWND) -> (i32, i32) {
    // SAFETY: a style read and a monitor lookup on a window handle.
    unsafe {
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return (0, 0);
        }
        match monitor_areas(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) {
            Some((monitor, work)) => (work.x - monitor.x, work.y - monitor.y),
            None => (0, 0),
        }
    }
}

fn held_mods() -> Mods {
    // SAFETY: key state reads for this thread's input.
    let down = |vk| unsafe { GetKeyState(vk as i32) } < 0;
    Mods {
        ctrl: down(VK_CONTROL.0),
        shift: down(VK_SHIFT.0),
        alt: down(VK_MENU.0),
    }
}

struct State {
    chrome: RefCell<Box<dyn FnMut() -> Chrome>>,
    /// Used when the chrome callback is busy (a hit test from inside it) or panicked.
    last_chrome: RefCell<Chrome>,
    event: RefCell<Box<dyn FnMut(Event)>>,
    session_ending: Box<dyn Fn()>,
    /// Events raised while the callback runs (it may send messages to this window) wait here
    /// and are delivered when it returns, in order.
    queue: RefCell<VecDeque<Event>>,
    hovering: Cell<bool>,
}

impl State {
    fn emit(&self, event: Event) {
        self.queue.borrow_mut().push_back(event);
        let Ok(mut on) = self.event.try_borrow_mut() else {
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

    fn chrome(&self) -> Chrome {
        if let Ok(mut ask) = self.chrome.try_borrow_mut() {
            if let Ok(chrome) = catch_unwind(AssertUnwindSafe(&mut *ask)) {
                *self.last_chrome.borrow_mut() = chrome;
            }
        }
        self.last_chrome.borrow().clone()
    }

    fn hover(&self, hwnd: HWND, on: bool) {
        if self.hovering.replace(on) == on {
            return;
        }
        if on {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: a local structure with its size set.
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        self.emit(Event::MaxButtonHover(on));
    }
}

/// Signed coordinates packed in lParam.
fn point_of(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xFFFF) as u16 as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
    )
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the `State` boxed by `attach`, alive until WM_NCDESTROY below.
    let state = unsafe { &*(data as *const State) };
    let on_max_button = wparam.0 == HTMAXBUTTON as usize;
    match msg {
        WM_NCHITTEST => {
            if let Some((client, _)) = frame_metrics(hwnd.0 as isize) {
                let (x, y) = point_of(lparam);
                let border = match shown(hwnd) {
                    Shown::Maximized => (0, 0),
                    Shown::Normal | Shown::Minimized => resize_border(hwnd.0 as isize),
                };
                let hit = hit_test(
                    (x - client.x, y - client.y),
                    (client.w, client.h),
                    border,
                    &state.chrome(),
                );
                return LRESULT(hit.code());
            }
        }
        WM_NCMOUSEMOVE => state.hover(hwnd, on_max_button),
        WM_NCMOUSELEAVE | WM_MOUSEMOVE => state.hover(hwnd, false),
        // Down and double click are swallowed so the OS neither tracks nor paints a classic
        // button; the click is the release.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_max_button => return LRESULT(0),
        WM_NCLBUTTONUP if on_max_button => {
            state.emit(Event::MaxButtonClick);
            return LRESULT(0);
        }
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK | WM_XBUTTONUP => {
            let button = ((wparam.0 >> 16) & 0xFFFF) as u16;
            if msg != WM_XBUTTONUP && (button == XBUTTON1 || button == XBUTTON2) {
                state.emit(Event::NavButton {
                    at: point_of(lparam),
                    forward: button == XBUTTON2,
                });
            }
            return LRESULT(1);
        }
        WM_SETTINGCHANGE => {
            let name = || {
                // SAFETY: for WM_SETTINGCHANGE a non-zero lParam is a NUL-terminated string.
                (lparam.0 != 0)
                    .then(|| unsafe { PCWSTR(lparam.0 as *const u16).to_string() }.ok())
                    .flatten()
            };
            if is_immersive_color_change(msg, name) {
                state.emit(Event::ThemeChanged);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(chord) = key_chord(msg, wparam.0, lparam.0, held_mods()) {
                state.emit(Event::Key(chord));
            }
        }
        WM_QUERYENDSESSION => {
            // A panic must not unwind into the window procedure.
            let _ = catch_unwind(AssertUnwindSafe(&state.session_ending));
            return LRESULT(1);
        }
        WM_ENDSESSION => state.emit(Event::SessionEnded {
            ending: wparam.0 != 0,
        }),
        WM_WINDOWPOSCHANGED => {
            // SAFETY: for WM_WINDOWPOSCHANGED lParam points at a WINDOWPOS.
            let flags = unsafe { (*(lparam.0 as *const WINDOWPOS)).flags };
            if !(flags.contains(SWP_NOMOVE) && flags.contains(SWP_NOSIZE)) {
                state.emit(Event::PlacementChanged);
            }
        }
        // winit keeps a maximized window's old pixel size on a monitor of another scale;
        // the OS's suggested rectangle is the one that fills the new monitor.
        WM_DPICHANGED if unsafe { IsZoomed(hwnd) }.as_bool() => {
            // SAFETY: for WM_DPICHANGED lParam points at a RECT; it is copied before winit
            // runs. The arguments are the ones this procedure received.
            unsafe {
                let r = *(lparam.0 as *const RECT);
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return result;
            }
        }
        WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => state.emit(Event::Deactivated),
        WM_NCDESTROY => {
            // SAFETY: the subclass is removed before its state is freed; nothing calls it
            // after this.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
                let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                drop(Box::from_raw(data as *mut State));
                return result;
            }
        }
        _ => {}
    }
    // SAFETY: the arguments are the ones this procedure received.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
