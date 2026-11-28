mod common;

use std::time::Duration;

use common::{launch, print_window, App, Opts};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
    VK_F24, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    }
}

fn send(keys: &[VIRTUAL_KEY]) -> u32 {
    let mut v: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| key(*k, true)));
    unsafe { SendInput(&v, std::mem::size_of::<INPUT>() as i32) }
}

fn gated() -> bool {
    if std::env::var_os("PROBE_SENDINPUT").is_none() {
        println!("skipped: set PROBE_SENDINPUT=1 (synthetic keyboard input)");
        return false;
    }
    true
}

#[test]
fn m3_sendinput_on_a_separate_desktop() {
    if !gated() {
        return;
    }
    let name = format!("ui-test-probe-{}", std::process::id());
    let desk = unsafe { CreateDesktopW(&HSTRING::from(name.as_str()), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), 0x10000000, None).unwrap() };
    let app = launch(Opts { pos: Some((100, 100)), renderer: Some("software"), desktop: Some(format!("WinSta0\\{name}")), active: true, ..Default::default() });
    let raw = desk.0 as isize;
    let hwnd = app.hwnd.0 as isize;
    let report = std::thread::spawn(move || {
        let desk = windows::Win32::System::StationsAndDesktops::HDESK(raw as *mut _);
        let set = unsafe { SetThreadDesktop(desk) }.map_err(|e| e.to_string());
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        let sf = unsafe { SetForegroundWindow(windows::Win32::Foundation::HWND(hwnd as *mut _)) }.as_bool();
        let sent = send(&[VK_F24]);
        let err = unsafe { windows::Win32::Foundation::GetLastError() };
        let shot = print_window(windows::Win32::Foundation::HWND(hwnd as *mut _));
        format!("SetThreadDesktop={set:?} fg-on-thread-desktop={fg:#x} app={hwnd:#x} SetForegroundWindow={sf} SendInput={sent} lasterr={err:?} PrintWindow ok={} colors={}", shot.ok, shot.distinct_colors())
    })
    .join()
    .unwrap();
    let got = app.wait_state("vk=0x87", Duration::from_secs(3));
    println!("{report}\nF24 reached app on hidden desktop: {}", got.is_ok());
    println!("--- state ---\n{}", app.state());
    drop(app);
    unsafe {
        let _ = CloseDesktop(desk);
    }
    assert!(got.is_err(), "if this ever passes, SendInput reaches a non-input desktop");
}

#[test]
fn m3_sendinput_with_foreground_on_user_desktop() {
    if !gated() {
        return;
    }
    let before = unsafe { GetForegroundWindow() };
    let app: App = launch(Opts { pos: Some((-12000, -12000)), active: true, ..Default::default() });
    let fg_ok = common::wait_for(Duration::from_secs(3), || {
        unsafe {
            let _ = SetForegroundWindow(app.hwnd);
        }
        (unsafe { GetForegroundWindow() } == app.hwnd).then_some(())
    });
    if fg_ok.is_none() {
        println!("aborted: could not make the app foreground, sending nothing");
        return;
    }
    let sent = send(&[VK_F24]);
    let f24 = app.wait_state("F24", Duration::from_secs(3));
    let mut chord = None;
    if f24.is_ok() && unsafe { GetForegroundWindow() } == app.hwnd {
        send(&[VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(0x31)]);
        chord = Some(app.wait_state("vk=0x31", Duration::from_secs(3)));
        std::thread::sleep(Duration::from_millis(200));
    }
    unsafe {
        let _ = SetForegroundWindow(before);
    }
    let state = app.state();
    println!("SendInput={sent} F24 arrived={}", f24.is_ok());
    for l in state.lines().filter(|l| l.contains("0x31") || l.contains("U+0021") || l.contains("U+0031") || l.contains("F24")) {
        println!("{l}");
    }
    println!("foreground restored: {}", unsafe { GetForegroundWindow() } == before);
    assert!(f24.is_ok());
    let line = state.lines().find(|l| l.starts_with('[') && l.contains("Ctrl+Shift+")).unwrap_or("").to_string();
    assert!(chord.map(|c| c.is_ok()).unwrap_or(false) && line.contains("'!' [U+0021]"), "Ctrl+Shift+1 arrives as '!' with vk 0x31: {line}");
}
