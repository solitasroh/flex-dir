//! What the screen needs from the OS window: the move loop of the self-drawn title bar, the
//! virtual keys and theme changes its window procedure sees, native menus, and file drags in
//! and out.

/// Hands the window to the system's move loop, as a press on a native caption would.
#[cfg(windows)]
pub(crate) fn begin_move(window: &slint::Window) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, HTCAPTION, WM_NCLBUTTONDOWN};

    let Some(hwnd) = os::handle(window) else {
        return;
    };
    // Posted, not sent: the move loop must not start inside the Slint callback that asked.
    // SAFETY: both calls take the handle of our own live window and no pointers.
    unsafe {
        let _ = ReleaseCapture();
        let _ = PostMessageW(
            Some(HWND(hwnd as *mut _)),
            WM_NCLBUTTONDOWN,
            WPARAM(HTCAPTION as usize),
            LPARAM(0),
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn begin_move(_window: &slint::Window) {}

#[cfg(windows)]
pub use os::{attach_when_shown, detach, drop_target};

#[cfg(windows)]
mod os {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use flexdir_core::command::{Command, Mods};
    use flexdir_core::msg::DropEffect;
    use flexdir_core::update::files::drop_effect;
    use flexdir_core::view::{MenuRowView, MenuView};
    use flexdir_win::dragdrop::{self, DropEvent, Keys};
    use flexdir_win::{theme, Cancel};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::ComponentHandle;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Ole::{IDropTarget, OleInitialize};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, PostMessageW, SetForegroundWindow,
        TrackPopupMenuEx, HMENU, MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
        MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_KEYDOWN, WM_NULL, WM_SETTINGCHANGE,
        WM_SYSKEYDOWN,
    };

    use crate::bridge::{menu_commands, Bridge};
    use crate::{pending, ui};

    /// `lParam` of the `WM_SETTINGCHANGE` that follows a light/dark switch.
    const THEME_AREA: &str = "ImmersiveColorSet";
    const SUBCLASS_ID: usize = 1;

    /// How often the native window is looked for until it exists.
    const LOOK_AGAIN: Duration = Duration::from_millis(10);

    thread_local! {
        /// The UI thread's bridge, for the window procedure, which gets no closure.
        static BRIDGE: RefCell<Option<Rc<Bridge>>> = const { RefCell::new(None) };
        /// Looks for the native window until `attach` finds it.
        static LOOKING: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    }

    pub(super) fn handle(window: &slint::Window) -> Option<isize> {
        let handle = window.window_handle();
        match handle.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }

    /// Reads the OS theme off the UI thread and shows it once it is known.
    fn follow_os_theme() {
        let read = std::thread::Builder::new().name("flex-dir theme".into());
        // A read that cannot start leaves the theme as it is.
        let _ = read.spawn(|| {
            let Ok(dark) = theme::os_is_dark(&Cancel::new()) else {
                return;
            };
            let _ = slint::invoke_from_event_loop(move || {
                BRIDGE.with(|b| {
                    if let Some(bridge) = &*b.borrow() {
                        bridge.set_os_dark(dark);
                    }
                })
            });
        });
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => BRIDGE.with(|b| {
                // A window procedure re-entered while the bridge is being set: skip the key.
                if let Ok(Some(bridge)) = b.try_borrow().as_deref() {
                    bridge.virtual_key_down(wparam.0 as u16);
                }
            }),
            WM_SETTINGCHANGE if lparam.0 != 0 => {
                // SAFETY: for this message a non-null lParam is a NUL-terminated string that
                // lives for the call.
                let area = unsafe { PCWSTR(lparam.0 as *const u16).to_string() };
                if area.is_ok_and(|area| area == THEME_AREA) {
                    follow_os_theme();
                }
            }
            _ => {}
        }
        // SAFETY: forwards the same message to the procedure this one was put in front of.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    fn mods(keys: Keys) -> Mods {
        Mods {
            ctrl: keys.ctrl,
            shift: keys.shift,
            alt: keys.alt,
        }
    }

    /// The window's drop target. `to_logical` turns a screen point (physical pixels) into a
    /// point of the window in logical pixels. Which effect the held keys mean is the core's
    /// rule; a drop only queues its message, so the dragging app is not kept waiting.
    pub fn drop_target(
        bridge: &Rc<Bridge>,
        to_logical: impl Fn((i32, i32)) -> (f32, f32) + 'static,
    ) -> IDropTarget {
        let bridge = bridge.clone();
        dragdrop::drop_target(move |event| match event {
            DropEvent::Enter { files, keys, at } | DropEvent::Over { files, keys, at } => {
                if files {
                    drop_effect(&bridge.drop_point(to_logical(at)), mods(keys))
                } else {
                    DropEffect::None
                }
            }
            DropEvent::Leave => DropEffect::None,
            DropEvent::Drop { paths, keys, at } => {
                let point = bridge.drop_point(to_logical(at));
                let effect = drop_effect(&point, mods(keys));
                if effect != DropEffect::None && !paths.is_empty() {
                    bridge.files_dropped(paths, point, effect);
                }
                effect
            }
        })
    }

    struct Popup(HMENU);

    impl Drop for Popup {
        fn drop(&mut self) {
            // SAFETY: the menu was made by `CreatePopupMenu` and is destroyed once; a
            // submenu appended to it goes with it.
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }

    /// Appends `rows`; a command row's id is its place among the menu's command rows,
    /// counted from 1 (0 is "nothing chosen").
    fn fill(menu: HMENU, rows: &[MenuRowView], next_id: &mut usize) -> windows::core::Result<()> {
        for row in rows {
            // SAFETY: `menu` is a live popup menu and every string outlives its call.
            unsafe {
                match row {
                    MenuRowView::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?,
                    MenuRowView::Item {
                        cmd,
                        label,
                        checked,
                        enabled,
                        ..
                    } => {
                        let mut flags = MF_STRING;
                        if *checked {
                            flags |= MF_CHECKED;
                        }
                        if !enabled || !pending::core_runs(*cmd) {
                            flags |= MF_GRAYED;
                        }
                        AppendMenuW(menu, flags, *next_id, &HSTRING::from(label.as_str()))?;
                        *next_id += 1;
                    }
                    MenuRowView::Submenu { label, rows } => {
                        let sub = CreatePopupMenu()?;
                        fill(sub, rows, next_id)?;
                        let flags: MENU_ITEM_FLAGS = MF_POPUP;
                        AppendMenuW(menu, flags, sub.0 as usize, &HSTRING::from(label.as_str()))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Shows `menu` at a screen point and waits in the menu's own loop until a row is picked
    /// or the menu goes away.
    fn track(hwnd: isize, menu: &MenuView, at: (i32, i32)) -> Option<Command> {
        let owner = HWND(hwnd as *mut _);
        // SAFETY: the menu is ours until `Popup` drops; `owner` is our own live window.
        let chosen = unsafe {
            let popup = Popup(CreatePopupMenu().ok()?);
            fill(popup.0, &menu.rows, &mut 1).ok()?;
            // Without it the menu does not close on a click elsewhere.
            let _ = SetForegroundWindow(owner);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenuEx(popup.0, flags.0, at.0, at.1, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            chosen.0
        };
        let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
        menu_commands(&menu.rows).get(index).copied()
    }

    /// Attaches once the native window exists and then calls `attached` with its handle.
    /// Showing the window only asks for one: the windowing library makes it inside the
    /// event loop, so there is none yet when `show` returns.
    pub fn attach_when_shown(
        ui: &ui::Main,
        bridge: &Rc<Bridge>,
        attached: impl Fn(isize) + 'static,
    ) {
        let (weak, bridge) = (ui.as_weak(), bridge.clone());
        let look = slint::Timer::default();
        look.start(slint::TimerMode::Repeated, LOOK_AGAIN, move || {
            let found = weak.upgrade().and_then(|ui| attach(&ui, &bridge));
            if let Some(hwnd) = found {
                LOOKING.with(|l| {
                    if let Some(look) = &*l.borrow() {
                        look.stop();
                    }
                });
                attached(hwnd);
            }
        });
        LOOKING.with(|l| *l.borrow_mut() = Some(look));
    }

    /// Puts the bridge behind the window: keys and theme changes from its window procedure,
    /// native menus, drags out and file drops in. Answers the window's handle, `None` while
    /// there is no native window.
    fn attach(ui: &ui::Main, bridge: &Rc<Bridge>) -> Option<isize> {
        let hwnd = handle(ui.window())?;
        BRIDGE.with(|b| *b.borrow_mut() = Some(bridge.clone()));
        // SAFETY: OLE is initialized on this thread before a window of it registers for
        // drops; the subclass procedure is a plain function and outlives the window.
        unsafe {
            let _ = OleInitialize(None);
            let _ = SetWindowSubclass(HWND(hwnd as *mut _), Some(window_proc), SUBCLASS_ID, 0);
        }

        bridge.set_menu_host(move |menu, at| track(hwnd, menu, at));
        bridge.set_drag_host(|paths| {
            if let Err(e) = dragdrop::drag_out(paths) {
                eprintln!("flex-dir: drag out: {e:?}");
            }
        });

        let weak = ui.as_weak();
        let target = drop_target(bridge, move |(x, y)| {
            let mut point = POINT { x, y };
            // SAFETY: our own window's handle and a local out-pointer.
            let _ = unsafe { ScreenToClient(HWND(hwnd as *mut _), &mut point) };
            let scale = weak.upgrade().map_or(1.0, |ui| ui.window().scale_factor());
            (point.x as f32 / scale, point.y as f32 / scale)
        });
        // The windowing library registered a target of its own for this window.
        dragdrop::revoke(hwnd);
        if let Err(e) = dragdrop::register(hwnd, &target) {
            eprintln!("flex-dir: drop target: {e:?}");
        }

        follow_os_theme();
        Some(hwnd)
    }

    /// Lets go of the bridge once the event loop has ended.
    pub fn detach() {
        LOOKING.with(|l| l.borrow_mut().take());
        BRIDGE.with(|b| b.borrow_mut().take());
    }
}
