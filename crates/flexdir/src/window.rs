//! What the screen needs from the OS window: the self-drawn title bar's hit test, the virtual
//! keys and theme changes its window procedure sees, where the window stands and when it
//! shows and hides (spec 06 §6, §7), native menus, and file drags in and out.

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
pub use os::{drop_target, placement_in_dips, placement_in_pixels, title_chrome, Host};

#[cfg(windows)]
mod os {
    use std::cell::{Cell, RefCell};
    use std::rc::{Rc, Weak};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use flexdir_core::command::{Command, MenuId, Mods};
    use flexdir_core::effect::UiAction;
    use flexdir_core::layout::{maximized_frame, ScreenRect, CAPTION_HEIGHT};
    use flexdir_core::location::Location;
    use flexdir_core::msg::{DropEffect, Input, Life, Msg};
    use flexdir_core::persist::{PerfPoint, WindowPlacement};
    use flexdir_core::update::files::drop_effect;
    use flexdir_core::view::{AppView, MenuRowView, MenuView};
    use flexdir_core::viewmode::Rect;
    use flexdir_win::dragdrop::{self, DropEvent, Keys};
    use flexdir_win::logs;
    use flexdir_win::window::{self as native, Chrome, Event, Hooks, Shown};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::{CloseRequestResponse, ComponentHandle};
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Ole::{IDropTarget, OleInitialize};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, IsWindowVisible, PostMessageW,
        SetForegroundWindow, ShowWindow, TrackPopupMenuEx, HMENU, MENU_ITEM_FLAGS, MF_CHECKED,
        MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SW_MINIMIZE, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        WM_NULL,
    };

    use crate::bridge::{menu_commands, Bridge};
    use crate::exec::Exec;
    use crate::runtime::Runtime;
    use crate::{pending, ui};

    /// How often the native window is looked for until it exists.
    const LOOK_AGAIN: Duration = Duration::from_millis(10);
    /// How long the session's end and the fatal exit wait for the state files.
    const SAVE_LIMIT: Duration = Duration::from_secs(5);
    /// The exit code of a process the crash rule gave up on.
    const FATAL_EXIT: i32 = 3;
    /// The DPI at which a pixel is a DIP.
    const DIP_DPI: f32 = 96.0;

    /// `ui/titlebar.slint`, in logical pixels: a caption button's width (`Theme.caption-width`)
    /// and a width the controls at the title bar's left end stay within. The title bar tells
    /// nobody where its controls are, so the left figure is a bound, not a measurement: past
    /// it the bar is taken for empty.
    const CAPTION_BUTTON: f32 = 46.0;
    const LEFT_CONTROLS: f32 = 320.0;
    /// The caption callback's numbers, as `ui/titlebar.slint` sends them.
    const MINIMIZE: i32 = 0;
    const MAXIMIZE: i32 = 1;

    /// The title bar for the hit test, in physical pixels from the client's top-left. The bar
    /// is `title_height` tall; the band the hit test takes for the caption starts below the
    /// top resize border, so its own height is what is left of the bar under that border.
    /// The maximize button is the middle one of three at the right end.
    pub fn title_chrome(client_width: i32, title_height: i32, border_y: i32, scale: f32) -> Chrome {
        let px = |v: f32| (v * scale).round() as i32;
        let button = px(CAPTION_BUTTON);
        let slot = |from_right: i32| ScreenRect {
            x: client_width - button * from_right,
            y: 0,
            w: button,
            h: title_height,
        };
        let left = ScreenRect {
            x: 0,
            y: 0,
            w: px(LEFT_CONTROLS),
            h: title_height,
        };
        Chrome {
            caption_height: (title_height - border_y).max(0),
            max_button: Some(slot(2)),
            interactive: vec![left, slot(3), slot(1)],
        }
    }

    /// A saved placement as the window's rectangle. The file holds what the C# app wrote: WPF
    /// units of 1/96 inch at the system DPI, the one scale a process without a DPI manifest
    /// sees. So the system DPI converts, whichever monitor the window is on.
    pub fn placement_in_pixels(placement: &WindowPlacement, system_dpi: u32) -> ScreenRect {
        let px = |v: f64| (v * f64::from(system_dpi) / f64::from(DIP_DPI)).round() as i32;
        ScreenRect {
            x: px(placement.x),
            y: px(placement.y),
            w: px(placement.w),
            h: px(placement.h),
        }
    }

    /// The window's rectangle in the unit the file holds: left, top, width, height.
    pub fn placement_in_dips(rect: ScreenRect, system_dpi: u32) -> (f32, f32, f32, f32) {
        let dip = |v: i32| v as f32 * DIP_DPI / system_dpi as f32;
        (dip(rect.x), dip(rect.y), dip(rect.w), dip(rect.h))
    }

    fn system_dpi() -> u32 {
        // SAFETY: reads a system setting and takes no pointers.
        unsafe { GetDpiForSystem() }
    }

    pub(super) fn handle(window: &slint::Window) -> Option<isize> {
        let handle = window.window_handle();
        match handle.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }

    fn is_visible(hwnd: isize) -> bool {
        // SAFETY: takes a handle value only.
        unsafe { IsWindowVisible(HWND(hwnd as *mut _)) }.as_bool()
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

    /// Shows the tray's menu and answers the row picked. May block in the menu's loop.
    type TrayMenu = Box<dyn Fn(&[MenuRowView]) -> Option<Command>>;

    /// The OS window behind the screen. It performs the core's window actions and turns what
    /// the window procedure sees into messages. The native window does not exist until the
    /// first show: the windowing library makes it inside the event loop.
    pub struct Host {
        ui: slint::Weak<ui::Main>,
        rt: Weak<Runtime>,
        bridge: Rc<Bridge>,
        exec: Arc<Exec>,
        state_folder: Option<Location>,
        hwnd: Cell<Option<isize>>,
        /// The placement asked for while there was no native window to give it to.
        wanted: Cell<Option<(ScreenRect, bool)>>,
        look: slint::Timer,
        tray_menu: RefCell<Option<TrayMenu>>,
        before_fatal_exit: RefCell<Option<Box<dyn Fn()>>>,
    }

    impl Host {
        /// Puts the window's side behind `rt`: its window actions, closing as hiding, and
        /// the caption buttons. Nothing is shown; the core's first activation does that.
        pub fn install(
            ui: &ui::Main,
            rt: &Rc<Runtime>,
            exec: Arc<Exec>,
            state_folder: Option<Location>,
        ) -> Rc<Host> {
            let host = Rc::new(Host {
                ui: ui.as_weak(),
                rt: Rc::downgrade(rt),
                bridge: rt.bridge().clone(),
                exec,
                state_folder,
                hwnd: Cell::new(None),
                wanted: Cell::new(None),
                look: slint::Timer::default(),
                tray_menu: RefCell::new(None),
                before_fatal_exit: RefCell::new(None),
            });

            let weak = Rc::downgrade(&host);
            rt.set_host(move |action, view| match weak.upgrade() {
                Some(host) => host.run(action, view),
                None => Some(action),
            });
            // Every way of closing asks the core, which hides the window and saves.
            let weak = Rc::downgrade(&host);
            ui.window().on_close_requested(move || {
                if let Some(host) = weak.upgrade() {
                    host.save_point(Life::CloseRequested);
                }
                CloseRequestResponse::KeepWindowShown
            });
            let weak = Rc::downgrade(&host);
            ui.on_caption(move |which| {
                if let Some(host) = weak.upgrade() {
                    host.caption(which);
                }
            });
            host
        }

        pub fn set_tray_menu(&self, show: impl Fn(&[MenuRowView]) -> Option<Command> + 'static) {
            *self.tray_menu.borrow_mut() = Some(Box::new(show));
        }

        /// Runs on the fatal exit after `error.log` has its entry, before the process ends.
        pub fn set_before_fatal_exit(&self, run: impl Fn() + 'static) {
            *self.before_fatal_exit.borrow_mut() = Some(Box::new(run));
        }

        /// Stops looking for a window once the event loop has ended.
        pub fn detach(&self) {
            self.look.stop();
        }

        fn send(&self, msg: Msg) {
            if let Some(rt) = self.rt.upgrade() {
                rt.dispatch(msg);
            }
        }

        /// A moment the core saves at. Where the window stands right now goes first: a
        /// window that was never moved has told nobody where it is.
        fn save_point(&self, life: Life) {
            if let Some(hwnd) = self.hwnd.get() {
                self.report_placement(hwnd);
            }
            self.send(Msg::Life(life));
        }

        fn run(self: &Rc<Self>, action: UiAction, view: &AppView) -> Option<UiAction> {
            match action {
                UiAction::PresentWindow => self.present(),
                UiAction::HideWindow => {
                    if let Some(ui) = self.ui.upgrade() {
                        report(ui.hide());
                    }
                }
                UiAction::ApplyPlacement => self.place(view),
                UiAction::Fatal { entry } => self.fatal(&entry),
                UiAction::ShowMenu { menu, .. } if menu.id == MenuId::Tray => self.tray(&menu),
                other => return Some(other),
            }
            None
        }

        fn caption(&self, which: i32) {
            match (which, self.hwnd.get()) {
                // SAFETY: a show command on our own window.
                (MINIMIZE, Some(hwnd)) => unsafe {
                    let _ = ShowWindow(HWND(hwnd as *mut _), SW_MINIMIZE);
                },
                (MAXIMIZE, Some(hwnd)) => native::toggle_maximized(hwnd),
                (MINIMIZE | MAXIMIZE, None) => {}
                _ => self.save_point(Life::CloseRequested),
            }
        }

        fn tray(&self, menu: &MenuView) {
            let picked = match &*self.tray_menu.borrow() {
                Some(show) => show(&menu.rows),
                None => None,
            };
            if let Some(cmd) = picked {
                self.send(Msg::Command {
                    cmd,
                    target: menu.target,
                });
            }
        }

        /// `Show()` then `Activate()`. A window coming up from hidden is checked against
        /// the monitors there are now, and the core is told it is on screen again.
        fn present(self: &Rc<Self>) {
            let asked = Instant::now();
            let Some(ui) = self.ui.upgrade() else {
                return;
            };
            // Hiding keeps the native window; should the windowing library ever make a new
            // one, it is found again like the first.
            match self.hwnd.get().filter(|h| handle(ui.window()) == Some(*h)) {
                Some(hwnd) => {
                    let was_hidden = !is_visible(hwnd);
                    report(ui.show());
                    self.came_up(hwnd, was_hidden, asked);
                }
                None => {
                    if let Some((at, _)) = self.wanted.get() {
                        // Roughly where it will stand, so it does not appear and then jump.
                        let window = ui.window();
                        window.set_position(slint::PhysicalPosition::new(at.x, at.y));
                        let size = (at.w.max(1) as u32, at.h.max(1) as u32);
                        window.set_size(slint::PhysicalSize::new(size.0, size.1));
                    }
                    report(ui.show());
                    self.look_for_window(asked);
                }
            }
        }

        fn came_up(&self, hwnd: isize, was_hidden: bool, asked: Instant) {
            native::present(hwnd);
            if was_hidden {
                // A hidden window is not moved when a monitor goes away (spec 06 §6.5).
                native::bring_onscreen(hwnd);
                self.send(Msg::Life(Life::WindowShown));
            }
            self.exec
                .record_perf(PerfPoint::WindowShown, asked.elapsed());
        }

        fn look_for_window(self: &Rc<Self>, asked: Instant) {
            let weak = Rc::downgrade(self);
            self.look
                .start(slint::TimerMode::Repeated, LOOK_AGAIN, move || {
                    let Some(host) = weak.upgrade() else {
                        return;
                    };
                    let found = host.ui.upgrade().and_then(|ui| handle(ui.window()));
                    if let Some(hwnd) = found {
                        host.look.stop();
                        // Found again after a hide, the same window is attached already.
                        if host.hwnd.get() != Some(hwnd) {
                            host.attach(hwnd);
                        }
                        host.came_up(hwnd, true, asked);
                    }
                });
        }

        /// Stands between the window and its window procedure, and puts the bridge behind
        /// the window: native menus, drags out and file drops in.
        fn attach(self: &Rc<Self>, hwnd: isize) {
            self.hwnd.set(Some(hwnd));
            self.exec.set_owner(hwnd);
            let (chrome, events) = (Rc::downgrade(self), Rc::downgrade(self));
            let hooks = Hooks {
                chrome: Box::new(move || match chrome.upgrade() {
                    Some(host) => host.chrome(hwnd),
                    None => Chrome::default(),
                }),
                event: Box::new(move |event| {
                    if let Some(host) = events.upgrade() {
                        host.on_event(hwnd, event);
                    }
                }),
            };
            if let Err(e) = native::attach(hwnd, hooks) {
                eprintln!("flex-dir: window: {e:?}");
            }

            let bridge = &self.bridge;
            bridge.set_menu_host(move |menu, at| track(hwnd, menu, at));
            bridge.set_drag_host(|paths| {
                if let Err(e) = dragdrop::drag_out(paths) {
                    eprintln!("flex-dir: drag out: {e:?}");
                }
            });
            let weak = self.ui.clone();
            let target = drop_target(bridge, move |(x, y)| {
                let mut point = POINT { x, y };
                // SAFETY: our own window's handle and a local out-pointer.
                let _ = unsafe { ScreenToClient(HWND(hwnd as *mut _), &mut point) };
                let scale = weak.upgrade().map_or(1.0, |ui| ui.window().scale_factor());
                (point.x as f32 / scale, point.y as f32 / scale)
            });
            // SAFETY: OLE is initialized on this thread before a window of it registers
            // for drops.
            let _ = unsafe { OleInitialize(None) };
            // The windowing library registered a target of its own for this window.
            dragdrop::revoke(hwnd);
            if let Err(e) = dragdrop::register(hwnd, &target) {
                eprintln!("flex-dir: drop target: {e:?}");
            }

            // The window is up now, so a maximized placement lands on its own monitor.
            if let Some((normal, maximized)) = self.wanted.take() {
                native::apply_placement(hwnd, normal, maximized);
            }
            self.report_placement(hwnd);
            if let Some(ui) = self.ui.upgrade() {
                ui.invoke_focus_list();
            }
        }

        fn chrome(&self, hwnd: isize) -> Chrome {
            let scale = match self.ui.upgrade() {
                Some(ui) => ui.window().scale_factor(),
                None => return Chrome::default(),
            };
            let Some((client, work)) = native::frame_metrics(hwnd) else {
                return Chrome::default();
            };
            let maximized = native::placement(hwnd).is_some_and(|p| p.shown == Shown::Maximized);
            let logical = |r: ScreenRect| Rect {
                x: r.x as f32 / scale,
                y: r.y as f32 / scale,
                w: r.w as f32 / scale,
                h: r.h as f32 / scale,
            };
            let frame = maximized_frame(maximized, logical(client), logical(work));
            let title = ((CAPTION_HEIGHT + frame.margin.top) * scale).round() as i32;
            let border_y = if maximized {
                0
            } else {
                native::resize_border(hwnd).1
            };
            title_chrome(client.w, title, border_y, scale)
        }

        fn on_event(&self, hwnd: isize, event: Event) {
            match event {
                Event::Key(chord) => self.bridge.virtual_key_down(chord.vk.0),
                Event::ThemeChanged => self.send(Msg::Life(Life::SystemThemeChanged)),
                // The last chance to save for someone who restarts with the window up; the
                // session is neither refused nor delayed beyond the write.
                Event::SessionEnding => {
                    self.save_point(Life::SessionEnding);
                    self.exec.wait_saved(SAVE_LIMIT);
                }
                Event::SessionEnded { .. } => {}
                Event::PlacementChanged => self.report_placement(hwnd),
                Event::Deactivated => self.save_point(Life::WindowDeactivated),
                // The screen has no way to be told its maximize button is hovered.
                Event::MaxButtonHover(_) => {}
                Event::MaxButtonClick => native::toggle_maximized(hwnd),
            }
        }

        fn report_placement(&self, hwnd: isize) {
            let Some(placement) = native::placement(hwnd) else {
                return;
            };
            let (x, y, w, h) = placement_in_dips(placement.normal, system_dpi());
            self.send(Msg::Input(Input::WindowPlacement {
                x,
                y,
                w,
                h,
                maximized: placement.shown == Shown::Maximized,
                minimized: placement.shown == Shown::Minimized,
            }));
        }

        fn place(&self, view: &AppView) {
            let Some(placement) = &view.placement else {
                return;
            };
            let normal = placement_in_pixels(placement, system_dpi());
            match self.hwnd.get() {
                Some(hwnd) => native::apply_placement(hwnd, normal, placement.maximized),
                None => self.wanted.set(Some((normal, placement.maximized))),
            }
        }

        /// The crash rule gave up. The entries asked for before this one are let onto the
        /// disk first, so the file stays in order; then this one, synchronously, because
        /// nothing after the exit would write it.
        fn fatal(&self, entry: &str) {
            self.exec.wait_saved(SAVE_LIMIT);
            if let Some(dir) = &self.state_folder {
                logs::error(dir, entry);
            }
            if let Some(run) = &*self.before_fatal_exit.borrow() {
                run();
            }
            std::process::exit(FATAL_EXIT);
        }
    }

    fn report<E: std::fmt::Display>(result: Result<(), E>) {
        if let Err(e) = result {
            eprintln!("flex-dir: {e}");
        }
    }
}
