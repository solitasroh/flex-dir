//! The built `flexdir.exe` with its real window, on a desktop of its own: what UI Automation
//! reads and invokes, whether the window paints in the OS theme, and that closing hides it.
//! The user's desktop is never touched and its foreground window stays where it was.
#![cfg(windows)]

mod desktop;

use std::time::Duration;

use desktop::{wait_for, Desktop, Uia, Window};
use flexdir_win::{theme, Cancel};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const EXE: &str = env!("CARGO_BIN_EXE_flexdir");
const STEP: Duration = Duration::from_secs(20);
const WHOLE: Duration = Duration::from_secs(90);

/// `Theme.editor` of `ui/theme.slint`, the face of the item area: dark, light.
const EDITOR_DARK: u32 = 0x1f2226;
const EDITOR_LIGHT: u32 = 0xffffff;

/// Virtual key and scan code.
const F2: (u16, u8) = (0x71, 0x3C);
const ESCAPE: (u16, u8) = (0x1B, 0x01);

struct Seen {
    status: Vec<String>,
    rows: Vec<String>,
    crumbs: Vec<String>,
    invoked: bool,
    status_after_invoke: Option<Vec<String>>,
    editor_after_f2: bool,
    editor_gone_after_escape: bool,
    background: Option<u32>,
    colors: usize,
    hidden_after_close: bool,
    window_after_close: bool,
}

#[test]
fn the_real_window_shows_the_folder_selects_on_invoke_paints_the_theme_and_hides_on_close() {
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
    let os_dark = theme::os_is_dark(&Cancel::new()).expect("the theme setting reads");
    let background = if os_dark { EDITOR_DARK } else { EDITOR_LIGHT };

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

        let invoked = uia.invoke("row", "a.txt");
        let selected = |uia: &Uia| {
            let status = uia.names("status-left");
            let one = status.iter().any(|s| s.starts_with("3개 중 1개 선택"));
            one.then_some(status)
        };
        let status_after_invoke = wait_for(STEP, || selected(&uia));

        // The window procedure's virtual key is what makes F2 a command: Slint's own key
        // event carries no key the command table could match.
        let editor = |uia: &Uia| !uia.names("rename").is_empty();
        window.post_key(F2.0, F2.1);
        let editor_after_f2 = wait_for(STEP, || editor(&uia).then_some(())).is_some();
        window.post_key(ESCAPE.0, ESCAPE.1);
        let editor_gone_after_escape = wait_for(STEP, || (!editor(&uia)).then_some(())).is_some();
        // The empty part of the item area, below the three rows; the theme is read off
        // the UI thread, so it may arrive a moment after the first frame.
        let painted = |window: Window| {
            let colour = window.colour_from_corner(60, 120);
            colour.filter(|c| *c == background)
        };
        let seen_background =
            wait_for(STEP, || painted(window)).or_else(|| window.colour_from_corner(60, 120));

        window.post_close();
        let hidden = wait_for(STEP, || (!window.is_visible()).then_some(())).is_some();
        Ok(Seen {
            status: seen_open.0,
            rows: seen_open.1,
            crumbs: seen_open.2,
            invoked,
            status_after_invoke,
            editor_after_f2,
            editor_gone_after_escape,
            background: seen_background,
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
    assert!(seen.invoked, "the row takes UI Automation's Invoke");
    assert!(
        seen.status_after_invoke.is_some(),
        "invoking a row selects it and the status bar says so"
    );
    assert!(
        seen.editor_after_f2,
        "F2 from the window procedure opens the rename editor"
    );
    assert!(
        seen.editor_gone_after_escape,
        "Escape closes the rename editor"
    );
    assert_eq!(
        seen.background.map(|c| format!("{c:06x}")),
        Some(format!("{background:06x}")),
        "the item area is painted in the {} theme the OS is set to",
        if os_dark { "dark" } else { "light" }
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
