//! The built `flexdir.exe` with its real window, on a desktop of its own: what UI Automation
//! reads, whether the window paints, and that closing hides it. The user's desktop is never
//! touched and its foreground window stays where it was.
#![cfg(windows)]

mod desktop;

use std::time::Duration;

use desktop::{wait_for, Desktop, Uia, Window};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const EXE: &str = env!("CARGO_BIN_EXE_flexdir");
const STEP: Duration = Duration::from_secs(20);
const WHOLE: Duration = Duration::from_secs(90);

struct Seen {
    status: Vec<String>,
    rows: Vec<String>,
    crumbs: Vec<String>,
    colors: usize,
    hidden_after_close: bool,
    window_after_close: bool,
}

#[test]
fn the_real_window_shows_the_folder_paints_and_hides_on_close() {
    let folder = std::env::temp_dir().join(format!("flexdir-window-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("sub")).expect("create the folder");
    std::fs::write(folder.join("a.txt"), b"a").expect("write");
    std::fs::write(folder.join("b.txt"), b"b").expect("write");
    let path = folder.display().to_string();

    // SAFETY: reads a handle value.
    let foreground = unsafe { GetForegroundWindow() }.0 as isize;
    let desk = Desktop::new("window");
    // The software renderer needs no GPU surface, which a desktop nobody looks at may lack.
    let app = desk.launch(EXE, &[&path], &[("SLINT_BACKEND", "winit-software")]);
    let pid = app.pid;

    let seen = desk.on(WHOLE, move || -> Result<Seen, String> {
        let window = wait_for(STEP, || Window::of(pid, "flex-dir")).ok_or("no window")?;
        let uia = wait_for(STEP, || Uia::of(window)).ok_or("no automation root")?;
        let listed = |uia: &Uia| uia.names("status-left") == ["항목 3개"];
        wait_for(STEP, || listed(&uia).then_some(()))
            .ok_or_else(|| format!("status stayed {:?}", uia.names("status-left")))?;
        let colors = wait_for(STEP, || Some(window.distinct_colors()).filter(|n| *n > 1));
        let seen_open = (
            uia.names("status-left"),
            uia.names("row"),
            uia.names("crumb"),
        );

        window.post_close();
        let hidden = wait_for(STEP, || (!window.is_visible()).then_some(())).is_some();
        Ok(Seen {
            status: seen_open.0,
            rows: seen_open.1,
            crumbs: seen_open.2,
            colors: colors.unwrap_or(1),
            hidden_after_close: hidden,
            window_after_close: window.exists(),
        })
    });
    let still_running = app.is_running();
    // SAFETY: reads a handle value.
    let foreground_after = unsafe { GetForegroundWindow() }.0 as isize;
    drop(app);
    drop(desk);
    let _ = std::fs::remove_dir_all(&folder);

    let seen = seen.expect("the window was read");
    assert_eq!(seen.status, ["항목 3개"]);
    assert_eq!(seen.rows, ["sub", "a.txt", "b.txt"]);
    assert_eq!(
        seen.crumbs.last().map(String::as_str),
        folder.file_name().and_then(|n| n.to_str())
    );
    assert!(
        seen.colors > 1,
        "the window painted more than one flat colour"
    );
    assert!(seen.hidden_after_close, "WM_CLOSE hides the window");
    assert!(seen.window_after_close, "the same window is still there");
    assert!(
        still_running,
        "the process stays resident after its window closes"
    );
    assert_eq!(
        foreground, foreground_after,
        "the user's foreground window is untouched"
    );
}
