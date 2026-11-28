//! The built `flexdir.exe` with its real window, on a desktop of its own: what UI Automation
//! reads and invokes, whether the window paints in the OS theme, and that closing hides it.
//! The user's desktop is never touched and its foreground window stays where it was.
#![cfg(windows)]

mod desktop;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use desktop::{wait_for, Desktop, Process, Uia, Window};
use flexdir::window::placement_in_pixels;
use flexdir_core::persist::{ViewStateDoc, WindowPlacement};
use flexdir_win::instance::{self, Gate};
use flexdir_win::{theme, tray, Cancel};
use windows::core::HSTRING;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, WM_LBUTTONDBLCLK};

const EXE: &str = env!("CARGO_BIN_EXE_flexdir");
const STEP: Duration = Duration::from_secs(20);
const WHOLE: Duration = Duration::from_secs(90);

/// What keeps a started app apart from the user's own flex-dir: a state folder, a
/// single-instance name and a quit signal of its own, and no icon in the notification area.
struct Apart {
    root: PathBuf,
    state: PathBuf,
    instance: String,
    quit_event: String,
}

impl Apart {
    fn new(tag: &str) -> Apart {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let id = format!("flexdir-test-{}-{n}-{tag}", std::process::id());
        let root = std::env::temp_dir().join(&id);
        std::fs::create_dir_all(&root).expect("create the test's folder");
        Apart {
            state: root.join("state"),
            root,
            instance: format!("{id}-instance"),
            quit_event: format!("{id}-quit"),
        }
    }

    fn launch(&self, desk: &Desktop, args: &[&str]) -> Process {
        let state = self.state.display().to_string();
        let env = [
            // The software renderer needs no GPU surface, which a desktop nobody looks at
            // may lack.
            ("SLINT_BACKEND", "winit-software"),
            ("FLEXDIR_TEST_STATE_DIR", state.as_str()),
            ("FLEXDIR_TEST_INSTANCE_NAME", self.instance.as_str()),
            ("FLEXDIR_TEST_NO_TRAY_ICON", "1"),
            ("FLEXDIR_TEST_QUIT_EVENT", self.quit_event.as_str()),
        ];
        desk.launch(EXE, args, &env)
    }

    /// What picking `완전 종료` in the tray menu does.
    fn quit(&self) {
        // SAFETY: the name outlives the call; the handle is closed here.
        unsafe {
            let event = CreateEventW(None, true, false, &HSTRING::from(self.quit_event.as_str()))
                .expect("the quit event");
            SetEvent(event).expect("signal the quit event");
            let _ = CloseHandle(event);
        }
    }
}

impl Drop for Apart {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn system_dpi() -> u32 {
    // SAFETY: reads a system setting.
    unsafe { GetDpiForSystem() }
}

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
    let apart = Apart::new("window");
    let app = apart.launch(&desk, &[&path]);
    let pid = app.pid;
    let os_dark = theme::os_is_dark(&Cancel::new()).expect("the theme setting reads");
    let background = if os_dark { EDITOR_DARK } else { EDITOR_LIGHT };

    let seen = desk.on(WHOLE, move || -> Result<Seen, String> {
        let window = wait_for(STEP, || Window::of(pid, "flex-dir")).ok_or("no window")?;
        let uia = wait_for(STEP, || live_root(window)).ok_or("no automation root")?;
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

/// An automation root that sees the screen. One taken in the moment between the window's
/// creation and the screen's own provider standing behind it stays blind for good, so a
/// root counts only once it shows the tab strip.
fn live_root(window: Window) -> Option<Uia> {
    Uia::of(window).filter(|uia| !uia.names("tab").is_empty())
}

/// The window of `pid` once one of its tabs is named `folder`.
fn showing(desk: &Desktop, pid: u32, folder: &str) -> Result<Window, String> {
    let folder = folder.to_string();
    desk.on(WHOLE, move || {
        let window = wait_for(STEP, || Window::of(pid, "flex-dir")).ok_or("no window")?;
        let uia = wait_for(STEP, || live_root(window)).ok_or("no automation root")?;
        let there = || uia.names("tab").contains(&folder);
        wait_for(STEP, || there().then_some(window)).ok_or_else(|| {
            let (tabs, status) = (uia.names("tab"), uia.names("status-left"));
            format!("the tabs stayed {tabs:?}, the status {status:?}")
        })
    })
}

/// Whether the window gets to be visible, or hidden, within the step limit.
fn becomes(desk: &Desktop, window: Window, visible: bool) -> bool {
    let turned = move || (window.is_visible() == visible).then_some(());
    desk.on(WHOLE, move || wait_for(STEP, turned).is_some())
}

fn folder_with_a_file(apart: &Apart, name: &str) -> (String, String) {
    let folder = apart.root.join(name);
    std::fs::create_dir_all(&folder).expect("create the folder");
    std::fs::write(folder.join("file.txt"), b"x").expect("write");
    (folder.display().to_string(), name.to_string())
}

fn lines_with(text: &str, what: &str) -> usize {
    text.lines().filter(|l| l.contains(what)).count()
}

#[test]
fn later_runs_reach_the_resident_one_which_ends_only_when_told_and_comes_back_as_it_was() {
    let apart = Apart::new("resident");
    let (a, a_name) = folder_with_a_file(&apart, "first");
    let (b, b_name) = folder_with_a_file(&apart, "second");
    let desk = Desktop::new("resident");

    let resident = apart.launch(&desk, &[&a]);
    let pid = resident.pid;
    let window = showing(&desk, pid, &a_name).expect("the first run shows its folder");

    let second = apart.launch(&desk, &[&b]);
    assert_eq!(second.wait_exit(STEP), Some(0), "a second run hands over");
    let after_second = showing(&desk, pid, &b_name).expect("the resident run opens it");
    assert_eq!(after_second.id(), window.id());

    desk.on(STEP, move || window.post_close());
    assert!(becomes(&desk, window, false), "closing hides the window");
    assert!(resident.is_running(), "and the process stays");

    let third = apart.launch(&desk, &[]);
    assert_eq!(third.wait_exit(STEP), Some(0));
    assert!(
        becomes(&desk, window, true),
        "a run without arguments shows"
    );
    assert!(
        desk.on(STEP, move || window.exists()),
        "the same window, not a new one"
    );

    // The tray icon's double click, as its hidden window gets it from the notification area.
    desk.on(STEP, move || window.post_close());
    assert!(becomes(&desk, window, false));
    let found_tray = desk.on(STEP, move || {
        let tray = Window::of_class(pid, "flex-dir tray")?;
        tray.post(tray::CALLBACK, WM_LBUTTONDBLCLK as isize);
        Some(())
    });
    assert!(
        found_tray.is_some(),
        "the tray's window exists without its icon"
    );
    assert!(becomes(&desk, window, true), "the tray opens the window");
    let placed = desk.on(STEP, move || window.rect());

    apart.quit();
    assert_eq!(resident.wait_exit(STEP), Some(0), "told to quit, it ends");
    assert!(
        matches!(instance::acquire(&apart.instance), Ok(Gate::Primary(_))),
        "the instance mutex is free again"
    );

    let saved = ViewStateDoc::parse(
        &std::fs::read(apart.state.join("view-state.json"))
            .expect("the state was saved before the process ended"),
    )
    .global();
    let panes = saved.panes.clone().expect("the panes are remembered");
    let active = &panes[0].tabs[panes[0].active];
    assert_eq!(active.folder.display().to_display(), b);
    let spot = saved.window.clone().expect("the placement is remembered");
    let dpi = system_dpi();
    let rect = placement_in_pixels(&spot, dpi);
    assert_eq!((rect.x, rect.y, rect.w, rect.h), placed);
    let usage = std::fs::read_to_string(apart.state.join("usage.log")).expect("usage.log");
    assert_eq!(usage.lines().count(), 1, "four activations, one day");
    let perf = std::fs::read_to_string(apart.state.join("perf.log")).expect("perf.log");
    assert_eq!(lines_with(&perf, "\tColdStart\t"), 1);
    assert_eq!(lines_with(&perf, "\tWindowShown\t"), 4);
    assert!(!apart.state.join("error.log").exists());

    let again = apart.launch(&desk, &[]);
    let window = showing(&desk, again.pid, &b_name).expect("the next start opens the last folder");
    assert_eq!(desk.on(STEP, move || window.rect()), placed);
    apart.quit();
    assert_eq!(again.wait_exit(STEP), Some(0));
}

/// A `view-state.json` in the shape the C# app writes it, legacy members included.
fn csharp_view_state(first: &str, second: &str, third: &str, maximized: bool) -> String {
    let escaped = |path: &str| path.replace('\\', "\\\\");
    format!(
        r#"{{
  "global": {{
    "splitterRatio": 0.5,
    "window": {{
      "x": 100,
      "y": 80,
      "width": 1280,
      "height": 800,
      "maximized": {}
    }},
    "leftFolder": null,
    "rightFolder": null,
    "treeVisible": true,
    "treeWidth": 220,
    "leftColumns": null,
    "rightColumns": null,
    "leftTabs": null,
    "rightTabs": null,
    "panes": [
      {{
        "tabs": {{
          "tabs": [
            {{
              "folder": "{}",
              "isPinned": true,
              "title": "일감"
            }},
            {{
              "folder": "{}",
              "isPinned": null,
              "title": null
            }}
          ],
          "activeIndex": 1
        }},
        "columns": {{
          "name": 400,
          "size": 70,
          "type": 200,
          "modified": 180
        }}
      }},
      {{
        "tabs": {{
          "tabs": [
            {{
              "folder": "{}",
              "isPinned": null,
              "title": null
            }}
          ],
          "activeIndex": 0
        }},
        "columns": null
      }}
    ],
    "paneCount": 2,
    "rowRatio": 0.5
  }},
  "folders": null
}}"#,
        maximized,
        escaped(first),
        escaped(second),
        escaped(third)
    )
}

#[test]
fn a_maximized_window_comes_back_maximized_and_keeps_the_spot_it_restores_to() {
    let apart = Apart::new("maximized");
    let (first, _) = folder_with_a_file(&apart, "one");
    let (second, second_name) = folder_with_a_file(&apart, "two");
    let (third, _) = folder_with_a_file(&apart, "three");
    std::fs::create_dir_all(&apart.state).expect("create the state folder");
    std::fs::write(
        apart.state.join("view-state.json"),
        csharp_view_state(&first, &second, &third, true),
    )
    .expect("write the state");

    let desk = Desktop::new("maximized");
    let app = apart.launch(&desk, &[]);
    let window = showing(&desk, app.pid, &second_name).expect("the window comes up");
    let maximized = move || window.is_maximized().then_some(());
    assert!(
        desk.on(WHOLE, move || wait_for(STEP, maximized).is_some()),
        "the window is maximized once it is up"
    );
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    // The spot it would restore to, not the monitor it filled.
    let kept = ViewStateDoc::parse(
        &std::fs::read(apart.state.join("view-state.json")).expect("the state is still there"),
    )
    .global();
    let wanted = WindowPlacement {
        x: 100.0,
        y: 80.0,
        w: 1280.0,
        h: 800.0,
        maximized: true,
    };
    let spot = kept.window.expect("the placement is remembered");
    assert!(spot.maximized);
    let dpi = system_dpi();
    assert_eq!(
        placement_in_pixels(&spot, dpi),
        placement_in_pixels(&wanted, dpi)
    );
}

#[test]
fn the_state_and_settings_the_csharp_app_left_are_restored() {
    let apart = Apart::new("csharp");
    let (first, _) = folder_with_a_file(&apart, "one");
    let (second, second_name) = folder_with_a_file(&apart, "two");
    let (third, _) = folder_with_a_file(&apart, "three");
    std::fs::create_dir_all(&apart.state).expect("create the state folder");
    std::fs::write(
        apart.state.join("view-state.json"),
        csharp_view_state(&first, &second, &third, false),
    )
    .expect("write the state");
    let settings = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../flexdir-core/tests/fixtures/persist/golden/settings/custom.json");
    std::fs::copy(settings, apart.state.join("settings.json")).expect("the C# settings");

    let desk = Desktop::new("csharp");
    let app = apart.launch(&desk, &[]);
    let window = showing(&desk, app.pid, &second_name).expect("the active tab's folder opens");
    let seen = desk.on(WHOLE, move || {
        let uia = live_root(window)?;
        // The settings say dark whatever the OS says.
        let dark = || window.colour_from_corner(60, 120) == Some(EDITOR_DARK);
        let painted_dark = wait_for(STEP, || dark().then_some(())).is_some();
        Some((
            uia.names("status-split"),
            uia.names("tab"),
            window.rect(),
            painted_dark,
        ))
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    let (split, tabs, rect, painted_dark) = seen.expect("the window was read");
    assert_eq!(split, ["2분할"]);
    // Both panes' tabs: those on one line come back in name order, not left to right.
    assert_eq!(tabs, ["three", "two", "\u{C77C}\u{AC10}"]);
    let wanted = WindowPlacement {
        x: 100.0,
        y: 80.0,
        w: 1280.0,
        h: 800.0,
        maximized: false,
    };
    let px = placement_in_pixels(&wanted, system_dpi());
    assert_eq!(rect, (px.x, px.y, px.w, px.h));
    assert!(painted_dark, "the theme setting was read");

    let kept = ViewStateDoc::parse(
        &std::fs::read(apart.state.join("view-state.json")).expect("the state is still there"),
    )
    .global();
    assert_eq!(kept.pane_count, 2);
    let panes = kept.panes.expect("the panes are remembered");
    assert_eq!(panes.len(), 2);
    assert_eq!(panes[0].tabs[0].title.as_deref(), Some("\u{C77C}\u{AC10}"));
    assert!(panes[0].tabs[0].pinned);
    assert_eq!(panes[0].active, 1);
    assert_eq!(panes[0].columns, [400.0, 70.0, 200.0, 180.0]);
}
