use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use slint::winit_030::winit;
use slint::ComponentHandle;
use ui_test_probe::{wire, DropTarget, Main, Probe};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Ole::{IDropTarget, OleInitialize, RegisterDragDrop};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_SYSKEYDOWN};

thread_local! {
    static P: RefCell<Option<Rc<Probe>>> = const { RefCell::new(None) };
}

fn hwnd_of(ui: &Main) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = ui.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _d: usize) -> LRESULT {
    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
        let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
        let line = format!(
            "(WM_KEYDOWN vk=0x{:02X} ctrl={} shift={} alt={})",
            wp.0,
            down(VK_CONTROL.0),
            down(VK_SHIFT.0),
            down(VK_MENU.0)
        );
        P.with(|p| {
            if let Some(p) = p.borrow().as_ref() {
                p.log.borrow_mut().push(line);
            }
        });
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { OleInitialize(None)? };
    let pos = std::env::var("PROBE_POS").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some((x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?))
    });
    let inactive = std::env::var_os("PROBE_INACTIVE").is_some();
    let skip_taskbar = std::env::var_os("PROBE_SKIP_TASKBAR").is_some();
    let hwnd_file = std::env::var("PROBE_HWND_FILE").ok();
    let log_file = std::env::var("PROBE_LOG_FILE").ok();
    let ghost = std::env::var("PROBE_GHOST").ok();
    let mut selector = slint::BackendSelector::new().backend_name("winit".into());
    if let Ok(r) = std::env::var("PROBE_RENDERER") {
        selector = selector.renderer_name(r);
    }
    selector
        .with_winit_window_attributes_hook(move |mut a| {
            if let Some((x, y)) = pos {
                a = a.with_position(winit::dpi::PhysicalPosition::new(x, y));
            }
            if inactive {
                a = a.with_active(false);
            }
            if skip_taskbar {
                use winit::platform::windows::WindowAttributesExtWindows;
                a = a.with_skip_taskbar(true);
            }
            a
        })
        .select()?;

    let ui = Main::new()?;
    let p = wire(&ui);
    P.with(|slot| *slot.borrow_mut() = Some(p.clone()));
    ui.show()?;
    if std::env::var_os("PROBE_FOCUS_LIST").is_some() {
        ui.invoke_focus_list();
    }

    let weak = ui.as_weak();
    let pp = p.clone();
    let timer = slint::Timer::default();
    let written = RefCell::new(String::new());
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(50), move || {
        if let Some(ui) = weak.upgrade() {
            let log = pp.log.borrow();
            let tail: Vec<&str> = log.iter().rev().take(3).rev().map(|s| s.as_str()).collect();
            let line = format!("키: {}", tail.join(" | "));
            if ui.get_keys_line() != line.as_str() {
                ui.set_keys_line(line.into());
            }
            let state = format!("{}\n{}\n{}\n{}", ui.get_status(), ui.get_drop_line(), format!("zone={} rename-row={} selected={} mode={}", ui.get_zone(), ui.get_rename_row(), ui.get_selected(), ui.get_mode()), log.join("\n"));
            if let Some(path) = &log_file {
                if *written.borrow() != state {
                    *written.borrow_mut() = state.clone();
                    let tmp = format!("{path}.tmp");
                    if std::fs::write(&tmp, &state).is_ok() {
                        let _ = std::fs::rename(&tmp, path);
                    }
                }
            }
        }
    });

    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(100), move || {
        let ui = weak.unwrap();
        let Some(hwnd) = hwnd_of(&ui) else { return };
        let target: IDropTarget = DropTarget {
            ui: ui.as_weak(),
            to_logical: Box::new(move |ui: &Main, at: &POINTL| {
                let mut pt = POINT { x: at.x, y: at.y };
                let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
                let s = ui.window().scale_factor();
                (pt.x as f32 / s, pt.y as f32 / s)
            }),
        }
        .into();
        if let Some(mode) = ghost.as_deref() {
            use windows::Win32::Foundation::{COLORREF, TRUE};
            use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
            use windows::Win32::UI::WindowsAndMessaging::*;
            unsafe {
                if mode == "cloak" {
                    let on = TRUE;
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const _ as *const _, 4);
                }
                if mode == "alpha" {
                    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as isize);
                    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
                }
                let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        let drop_ok = unsafe { RegisterDragDrop(hwnd, &target) }.is_ok();
        let sub_ok = unsafe { SetWindowSubclass(hwnd, Some(subclass), 1, 0) }.as_bool();
        let line = format!("HWND={:#x} drop={drop_ok} subclass={sub_ok} scale={}", hwnd.0 as usize, ui.window().scale_factor());
        println!("{line}");
        let _ = std::io::stdout().flush();
        if let Some(path) = &hwnd_file {
            let tmp = format!("{path}.tmp");
            if std::fs::write(&tmp, &line).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    });

    slint::run_event_loop_until_quit()?;
    drop(timer);
    Ok(())
}
