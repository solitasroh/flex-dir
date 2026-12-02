//! The built `flexdir.exe` with its real window, on a desktop of its own: what UI Automation
//! reads and invokes, whether the window paints in the OS theme, and that closing hides it.
//! The user's desktop is never touched and the app never takes its foreground window.
#![cfg(windows)]

mod desktop;
mod png;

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
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, ICON_BIG, ICON_SMALL, WM_GETICON,
    WM_LBUTTONDBLCLK, WM_NCHITTEST, WM_NCLBUTTONUP, WM_QUERYENDSESSION, WM_XBUTTONDOWN,
    WM_XBUTTONUP,
};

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
/// `Theme.editor-inactive`, the face of a pane that is not the active one, in the dark.
const EDITOR_INACTIVE_DARK: u32 = 0x1b1d21;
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

    let desk = Desktop::new("window");
    let apart = Apart::new("window");
    let app = apart.launch(&desk, &[&path]);
    let pid = app.pid;
    let os_dark = theme::os_is_dark(&Cancel::new()).expect("the theme setting reads");
    let background = if os_dark { EDITOR_DARK } else { EDITOR_LIGHT };

    let seen = desk.on(WHOLE, move || -> Result<Seen, String> {
        let window = wait_for(STEP, || Window::of(pid, "flex-dir")).ok_or("no window")?;
        on_screen(window);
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
    // The user may switch windows meanwhile; what must not happen is the app taking over.
    // SAFETY: reads the foreground window and the process it belongs to into a local.
    let foreground_owner = unsafe {
        let mut owner = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut owner));
        owner
    };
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
    assert_ne!(
        foreground_owner, pid,
        "the user's foreground window is not the app's"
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

/// What the taskbar and Alt+Tab draw for the window (spec 06 §1). A window with no icon of
/// its own gets the system's stock one, not the executable's.
#[test]
fn the_window_carries_an_icon_in_both_sizes() {
    let apart = Apart::new("icon");
    let (folder, name) = folder_with_a_file(&apart, "open");
    let desk = Desktop::new("icon");
    let app = apart.launch(&desk, &[&folder]);
    let window = showing(&desk, app.pid, &name).expect("the window shows its folder");
    let icons = desk.on(STEP, move || {
        [ICON_BIG, ICON_SMALL].map(|size| window.send(WM_GETICON, size as usize, 0))
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));
    assert!(icons.iter().all(|icon| *icon != 0), "{icons:?}");
}

#[test]
fn the_session_end_is_answered_once_the_state_is_on_the_disk() {
    let apart = Apart::new("session");
    let (folder, name) = folder_with_a_file(&apart, "open");
    let desk = Desktop::new("session");
    let app = apart.launch(&desk, &[&folder]);
    let window = showing(&desk, app.pid, &name).expect("the window shows its folder");
    assert!(!apart.state.join("view-state.json").exists());

    // What logging off sends; it comes back when the window has answered.
    let state = apart.state.clone();
    let (answer, saved) = desk.on(STEP, move || {
        let answer = window.send(WM_QUERYENDSESSION, 0, 0);
        (answer, std::fs::read(state.join("view-state.json")).ok())
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    assert_eq!(answer, 1, "the session's end is not refused");
    let saved = ViewStateDoc::parse(&saved.expect("the state is there at the answer")).global();
    let panes = saved.panes.expect("the panes are remembered");
    let active = &panes[0].tabs[panes[0].active];
    assert_eq!(active.folder.display().to_display(), folder);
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
        // The corner is in the second pane, which is not the active one.
        let face = || window.colour_from_corner(60, 120);
        let dark = || face().filter(|c| *c == EDITOR_INACTIVE_DARK);
        let painted = wait_for(STEP, dark).or_else(face);
        Some((
            uia.names("status-left").len(),
            uia.names("tab"),
            window.rect(),
            painted,
        ))
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    let (split, tabs, rect, painted) = seen.expect("the window was read");
    assert_eq!(split, 2, "one status bar per pane");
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
    assert_eq!(
        painted.map(|c| format!("{c:06x}")),
        Some(format!("{EDITOR_INACTIVE_DARK:06x}")),
        "the theme setting was read"
    );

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

/// Virtual keys and a scan code.
const CONTROL: u16 = 0x11;
const T: (u16, u8) = (0x54, 0x14);

/// `WM_NCHITTEST` answers.
const HTCLIENT: isize = 1;
const HTCAPTION: isize = 2;
const HTMAXBUTTON: isize = 9;

/// The spec's first and least window size (05 창 동작), in the unit the screen draws in.
const FIRST: (i32, i32) = (1280, 800);
const LEAST: (i32, i32) = (900, 560);

/// A length of the screen in the pixels of a window at `dpi`.
fn pixels(length: i32, dpi: u32) -> i32 {
    (length * dpi as i32 + 48) / 96
}

type Quad = (i32, i32, i32, i32);

fn middle((x, y, w, h): Quad) -> (i32, i32) {
    (x + w / 2, y + h / 2)
}

/// A point packed the way mouse messages carry one.
fn packed((x, y): (i32, i32)) -> isize {
    (((y as u16 as u32) << 16) | x as u16 as u32) as isize
}

/// Polls until `read` gives something `ok`, and says what it last gave when it never does.
fn until<T: std::fmt::Debug>(
    what: &str,
    read: impl Fn() -> T,
    ok: impl Fn(&T) -> bool,
) -> Result<T, String> {
    wait_for(STEP, || Some(read()).filter(&ok)).ok_or_else(|| format!("{what} stayed {:?}", read()))
}

#[test]
fn the_started_app_reads_its_drives_and_a_split_with_a_new_tab_outlasts_a_restart() {
    let apart = Apart::new("screen");
    let (folder, name) = folder_with_a_file(&apart, "first");
    let desk = Desktop::new("screen");
    let app = apart.launch(&desk, &[&folder]);
    let window = showing(&desk, app.pid, &name).expect("the window shows its folder");

    let seen = desk.on(WHOLE, move || -> Result<_, String> {
        let uia = live_root(window).ok_or("no automation root")?;
        // The first activation asked for the drives; their rows end like `(C:)`.
        let is_drive = |n: &String| n.ends_with(":)");
        let tree = until(
            "the tree",
            || uia.names("tree-node"),
            |rows| rows.iter().any(is_drive),
        )?;
        let split_at_first = uia.names("status-left").len();

        if !uia.invoke("split-preset", "2분할") {
            return Err(format!("no preset among {:?}", uia.names("split-preset")));
        }
        until("the split", || uia.names("status-left").len(), |n| *n == 2)?;
        let tabs = until("the tabs", || uia.names("tab").len(), |n| *n == 2)?;

        window.chord(CONTROL, T.0, T.1);
        let tabs_after = until("the tabs", || uia.names("tab").len(), |n| *n == tabs + 1)?;
        let (_, _, width, height) = window.rect();
        Ok((
            tree,
            split_at_first,
            tabs_after,
            (width, height),
            window.dpi(),
        ))
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));
    let (tree, split_at_first, tabs, size, dpi) = seen.expect("the screen was read");
    assert_eq!(
        size,
        (pixels(FIRST.0, dpi), pixels(FIRST.1, dpi)),
        "with nothing saved the window has the spec's first size at {dpi} dpi"
    );
    assert!(tree.contains(&"즐겨찾기".to_string()), "{tree:?}");
    assert_eq!(split_at_first, 1);
    assert_eq!(tabs, 3, "Ctrl+T adds a tab to the active pane");

    let again = apart.launch(&desk, &[]);
    let window = showing(&desk, again.pid, &name).expect("the next start shows the folder");
    let back = desk.on(WHOLE, move || {
        let uia = live_root(window)?;
        let split = wait_for(STEP, || {
            Some(uia.names("status-left").len()).filter(|n| *n > 0)
        });
        Some((split?, uia.names("tab").len()))
    });
    apart.quit();
    assert_eq!(again.wait_exit(STEP), Some(0));
    assert_eq!(back, Some((2, 3)));
}

struct Bar {
    hits: Vec<(&'static str, isize)>,
    least: (i32, i32),
    dpi: u32,
    crumbs_at_drive: Vec<String>,
    after_back: Vec<String>,
    settled: Vec<String>,
    answers: (isize, isize),
    maximized: bool,
    glyph_changed: bool,
}

#[test]
fn the_real_title_bar_takes_presses_on_its_controls_and_the_tree_and_the_back_button_move_the_pane()
{
    let apart = Apart::new("bar");
    let deep = apart.root.join("first").join("deep");
    std::fs::create_dir_all(&deep).expect("create the folders");
    let deep = deep.display().to_string();
    // The drive the test's folders are on: local, and there on every machine.
    let drive = format!("({})", &deep[..2]);
    let desk = Desktop::new("bar");
    let app = apart.launch(&desk, &[&deep]);
    let window = showing(&desk, app.pid, "deep").expect("the window shows its folder");

    let seen = desk.on(WHOLE, move || -> Result<Bar, String> {
        let uia = live_root(window).ok_or("no automation root")?;
        let rect = |id: &str, name: &str| {
            uia.rect(id, name)
                .ok_or_else(|| format!("no {id} {name:?} among {:?}", uia.names(id)))
        };
        let hit = |at: (i32, i32)| window.send(WM_NCHITTEST, 0, packed(at));

        let presets = rect("split-presets", "분할")?;
        let minimize = rect("caption-minimize", "")?;
        let between = ((presets.0 + presets.2 + minimize.0) / 2, middle(minimize).1);
        let hits = vec![
            (
                "a split preset",
                hit(middle(rect("split-preset", "3분할")?)),
            ),
            (
                "the favorites button",
                hit(middle(rect("pin-current", "현재 폴더를 즐겨찾기에 추가")?)),
            ),
            ("the minimize button", hit(middle(minimize))),
            ("the close button", hit(middle(rect("caption-close", "")?))),
            (
                "the maximize button",
                hit(middle(rect("caption-maximize", "")?)),
            ),
            ("the empty bar", hit(between)),
            ("the app's name", hit(middle(rect("app-name", "flex-dir")?))),
            ("a tab", hit(middle(rect("tab", "deep")?))),
        ];

        // deep -> first -> the drive's root, then one step back.
        if !uia.invoke("crumb", "first") {
            return Err(format!("no crumb among {:?}", uia.names("crumb")));
        }
        until("the tabs", || uia.names("tab"), |t| t == &["first"])?;
        let node = uia
            .names("tree-node")
            .into_iter()
            .find(|n| n.ends_with(&drive));
        let node = node.ok_or_else(|| format!("no {drive} among {:?}", uia.names("tree-node")))?;
        if !uia.invoke("tree-node", &node) {
            return Err(format!("{node} takes no Invoke"));
        }
        let crumbs_at_drive = until("the crumbs", || uia.names("crumb"), |c| c.len() == 1)?;

        let (left, top, _, _) = window.rect();
        let pane = middle(rect(
            "status-left",
            &uia.names("status-left")
                .into_iter()
                .next()
                .unwrap_or_default(),
        )?);
        let at = packed((pane.0 - left, pane.1 - top - 100));
        const XBUTTON1: usize = 1 << 16;
        let answers = (
            window.send(WM_XBUTTONDOWN, XBUTTON1, at),
            window.send(WM_XBUTTONUP, XBUTTON1, at),
        );
        let after_back = until("the tabs", || uia.names("tab"), |t| t != &crumbs_at_drive)?;
        // A second step, had the press been taken twice, would land on `deep`.
        std::thread::sleep(Duration::from_millis(500));
        let settled = uia.names("tab");

        // The maximize button's own click; the button then shows the other glyph, drawn
        // from what the core was told about the window.
        const HTMAXBUTTON_PRESS: usize = HTMAXBUTTON as usize;
        let button = rect("caption-maximize", "")?;
        let glyph = window.pixels(button);
        window.send(WM_NCLBUTTONUP, HTMAXBUTTON_PRESS, packed(middle(button)));
        let maximized = wait_for(STEP, || window.is_maximized().then_some(())).is_some();
        let redrawn = || {
            let now = window.pixels(rect("caption-maximize", "").ok()?);
            (now.len() == glyph.len() && now != glyph).then_some(())
        };
        let glyph_changed = wait_for(STEP, redrawn).is_some();
        Ok(Bar {
            hits,
            least: window.least_size(),
            dpi: window.dpi(),
            crumbs_at_drive,
            after_back,
            settled,
            answers,
            maximized,
            glyph_changed,
        })
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    let bar = seen.expect("the screen was read");
    assert_eq!(
        bar.hits,
        [
            ("a split preset", HTCLIENT),
            ("the favorites button", HTCLIENT),
            ("the minimize button", HTCLIENT),
            ("the close button", HTCLIENT),
            ("the maximize button", HTMAXBUTTON),
            ("the empty bar", HTCAPTION),
            ("the app's name", HTCAPTION),
            ("a tab", HTCLIENT),
        ]
    );
    assert_eq!(
        bar.least,
        (pixels(LEAST.0, bar.dpi), pixels(LEAST.1, bar.dpi)),
        "the window gets no smaller than the spec's least size at {} dpi",
        bar.dpi
    );
    assert_eq!(bar.crumbs_at_drive.len(), 1, "the drive's root is open");
    assert_eq!(bar.answers, (1, 1), "the back button's messages end here");
    assert_eq!(bar.after_back, ["first"]);
    assert_eq!(bar.settled, ["first"], "one press is one step back");
    assert!(bar.maximized, "the maximize button maximizes");
    assert!(
        bar.glyph_changed,
        "a maximized window draws the restore glyph on that button"
    );
}

struct Themed {
    icon_pixels: usize,
    light: Option<u32>,
    dark: Option<u32>,
    /// Pixels the capture holds that are not opaque or are pure black, in each theme.
    unpainted: [(usize, usize); 2],
}

/// Moves the window to its monitor's top-left corner. The OS cascades a new window and may
/// leave its bottom past the monitor; that part is drawn only once it comes on screen, so a
/// capture holds it black until then.
fn on_screen(window: Window) {
    let (wx, wy, _, _) = window.rect();
    let (x, y, _, _) = desktop::work_area((wx, wy));
    window.move_to(x, y);
}

/// How many pixels of what `PrintWindow` draws are not opaque, and how many are pure black:
/// neither theme paints either. The outermost ring is the frame the OS draws in its own colour.
fn unpainted(window: Window) -> (usize, usize) {
    let (w, h, pixels) = window.argb();
    let inside = |at: &usize| {
        let (x, y) = ((*at as i32) % w, (*at as i32) / w);
        x > 0 && y > 0 && x < w - 1 && y < h - 1
    };
    let drawn: Vec<u32> = (0..pixels.len())
        .filter(inside)
        .map(|at| pixels[at])
        .collect();
    let see_through = drawn.iter().filter(|p| **p >> 24 != 0xff).count();
    let black = drawn.iter().filter(|p| **p & 0x00ff_ffff == 0).count();
    (see_through, black)
}

#[test]
fn the_real_window_draws_type_icons_and_a_theme_picked_in_settings_is_painted_and_saved() {
    let apart = Apart::new("theme");
    let (folder, name) = folder_with_a_file(&apart, "themed");
    // The software renderer draws the glyphs itself; a Hangul name shows they come out.
    std::fs::write(apart.root.join("themed").join("한글 이름.txt"), b"x").expect("write");
    let desk = Desktop::new("theme");
    let app = apart.launch(&desk, &[&folder]);
    let window = showing(&desk, app.pid, &name).expect("the window shows its folder");

    let seen = desk.on(WHOLE, move || -> Result<Themed, String> {
        on_screen(window);
        let uia = live_root(window).ok_or("no automation root")?;
        let row = until("the rows", || uia.rect("row", "file.txt"), Option::is_some)?;
        let (x, y, _, h) = row.ok_or("no row")?;
        // The icon's place: 16 logical pixels square, 7 in from the row's left edge.
        let px = |v: i32| v * window.dpi() as i32 / 96;
        let icon = (x + px(7), y + (h - px(16)) / 2, px(16), px(16));
        let drawn = || {
            let face = window.colour_at(x + px(2), y + h / 2)?;
            let unlike = window.pixels(icon).iter().filter(|p| **p != face).count();
            Some(unlike).filter(|n| *n > 0)
        };
        let icon_pixels = wait_for(STEP, drawn).unwrap_or(0);

        let pick = |theme: &str, face: u32| -> Result<(Option<u32>, (usize, usize)), String> {
            for (id, name) in [
                ("activity-settings", "설정"),
                ("setting-radio", theme),
                ("setting-button", "닫기"),
            ] {
                let there = || uia.invoke(id, name).then_some(());
                wait_for(STEP, there)
                    .ok_or_else(|| format!("no {id} {name} among {:?}", uia.names(id)))?;
            }
            let painted = || window.colour_from_corner(60, 120).filter(|c| *c == face);
            let colour = wait_for(STEP, painted).or_else(|| window.colour_from_corner(60, 120));
            window.save(&format!("{}dpi-{theme}", window.dpi()));
            Ok((colour, unpainted(window)))
        };
        let (light, in_light) = pick("라이트", EDITOR_LIGHT)?;
        let (dark, in_dark) = pick("다크", EDITOR_DARK)?;
        Ok(Themed {
            icon_pixels,
            light,
            dark,
            unpainted: [in_light, in_dark],
        })
    });
    let saved = wait_for(STEP, || {
        let text = std::fs::read_to_string(apart.state.join("settings.json")).ok()?;
        let dense: String = text.split_whitespace().collect();
        dense.contains("\"theme\":\"Dark\"").then_some(())
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    let themed = seen.expect("the screen was read");
    assert!(
        themed.icon_pixels > 0,
        "the first row's icon place is painted with something"
    );
    let hex = |c: Option<u32>| c.map(|c| format!("{c:06x}"));
    assert_eq!(hex(themed.light), hex(Some(EDITOR_LIGHT)));
    assert_eq!(hex(themed.dark), hex(Some(EDITOR_DARK)));
    assert!(saved.is_some(), "settings.json says the theme is dark");
    assert_eq!(
        themed.unpainted,
        [(0, 0), (0, 0)],
        "every pixel is painted and opaque in the light theme and the dark one"
    );
}

/// The window on one monitor: its DPI, rectangle, client area, where the status bar ends,
/// what the hit test answers on the maximize button, and where UI Automation puts the tab
/// and the first row, from the client's top-left.
#[derive(Debug, PartialEq)]
struct Seated {
    dpi: u32,
    window: Quad,
    client: Quad,
    status_bottom: i32,
    max_button: isize,
    tab: Quad,
    row: Quad,
}

/// Where UI Automation puts the element `id` named `name`, from the client's top-left.
fn in_client(window: Window, uia: &Uia, id: &str, name: &str) -> Result<Quad, String> {
    let (x, y, w, h) = uia
        .rect(id, name)
        .ok_or_else(|| format!("no {id} {name:?} among {:?}", uia.names(id)))?;
    let (cx, cy, _, _) = window.client();
    Ok((x - cx, y - cy, w, h))
}

/// Moves the window to `to` and waits until it has the DPI `dpi` and the spec's first size
/// at that DPI.
fn seat(window: Window, uia: &Uia, to: (i32, i32), dpi: u32) -> Result<Seated, String> {
    window.move_to(to.0, to.1);
    let size = (pixels(FIRST.0, dpi), pixels(FIRST.1, dpi));
    let read = || {
        let (_, _, w, h) = window.rect();
        (window.dpi(), (w, h))
    };
    until("the DPI and size", read, |seen| *seen == (dpi, size))?;
    let client = window.client();
    // The status bar is laid out again for the new scale a moment after the move.
    let status = || {
        let name = uia
            .names("status-left")
            .into_iter()
            .next()
            .unwrap_or_default();
        uia.rect("status-left", &name)
            .map(|(_, y, _, h)| y + h)
            .unwrap_or(0)
    };
    let status_bottom = until("the status bar's bottom", status, |bottom| {
        (client.1 + client.3 - bottom).abs() <= 2
    })?;
    let max = uia
        .rect("caption-maximize", "")
        .ok_or("no maximize button")?;
    Ok(Seated {
        dpi: window.dpi(),
        window: window.rect(),
        client,
        status_bottom,
        max_button: window.send(WM_NCHITTEST, 0, packed(middle(max))),
        tab: in_client(window, uia, "tab", "moved")?,
        row: in_client(window, uia, "row", "file.txt")?,
    })
}

/// A rectangle measured at `from` DPI, in the pixels of `to` DPI.
fn rescaled((x, y, w, h): Quad, from: u32, to: u32) -> Quad {
    let px = |v: i32| (f64::from(v) * f64::from(to) / f64::from(from)).round() as i32;
    (px(x), px(y), px(w), px(h))
}

fn near(a: Quad, b: Quad) -> bool {
    let close = |p: i32, q: i32| (p - q).abs() <= 2;
    close(a.0, b.0) && close(a.1, b.1) && close(a.2, b.2) && close(a.3, b.3)
}

/// Spec 05 창 동작: a window moved to a monitor of another scale keeps its size in logical
/// pixels, fills its client area and keeps its title bar, and UI Automation sees the screen
/// laid out at the new scale.
#[test]
fn a_window_moved_to_a_monitor_of_another_scale_keeps_its_logical_size_and_title_bar() {
    let screens = {
        let desk = Desktop::new("scales");
        desk.on(STEP, desktop::monitors)
    };
    // The window starts at the system DPI, so going away and back changes the scale twice.
    let system = system_dpi();
    let home = screens.iter().find(|(_, dpi)| *dpi == system).copied();
    let away = screens.iter().find(|(_, dpi)| *dpi != system).copied();
    let (Some(away), Some(home)) = (away, home) else {
        println!("건너뜀: 배율이 다른 모니터가 둘 이상 있어야 한다 {screens:?}");
        return;
    };

    let apart = Apart::new("scales");
    let (folder, name) = folder_with_a_file(&apart, "moved");
    let desk = Desktop::new("scales");
    let app = apart.launch(&desk, &[&folder]);
    let window = showing(&desk, app.pid, &name).expect("the window shows its folder");
    let seen = desk.on(WHOLE, move || -> Result<_, String> {
        let uia = live_root(window).ok_or("no automation root")?;
        let at_start = (
            window.dpi(),
            in_client(window, &uia, "tab", "moved")?,
            until(
                "the first row",
                || in_client(window, &uia, "row", "file.txt"),
                Result::is_ok,
            )??,
        );
        let corner = |((x, y, _, _), _): ((i32, i32, i32, i32), u32)| (x + 60, y + 40);
        Ok((
            at_start,
            [
                seat(window, &uia, corner(away), away.1)?,
                seat(window, &uia, corner(home), home.1)?,
            ],
        ))
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));

    let ((start_dpi, tab, row), seen) = seen.unwrap_or_else(|e| panic!("{e}"));
    for (seated, monitor) in seen.iter().zip([away, home]) {
        let (w, h) = (pixels(FIRST.0, monitor.1), pixels(FIRST.1, monitor.1));
        let ((x, y, _, _), dpi) = monitor;
        assert_eq!(
            *seated,
            Seated {
                dpi,
                window: (x + 60, y + 40, w, h),
                client: (x + 60, y + 40, w, h),
                status_bottom: seated.status_bottom,
                max_button: HTMAXBUTTON,
                tab: seated.tab,
                row: seated.row,
            },
            "at {dpi} dpi"
        );
        let (tab_now, row_now) = (rescaled(tab, start_dpi, dpi), rescaled(row, start_dpi, dpi));
        assert!(
            near(seated.tab, tab_now) && near(seated.row, row_now),
            "at {dpi} dpi UI Automation puts the tab at {:?} and the first row at {:?}, not at \
             {tab_now:?} and {row_now:?}",
            seated.tab,
            seated.row
        );
    }
}

/// The window maximized on one monitor: whether it still is, its DPI, and how far each edge
/// of its rectangle reaches past the monitor's work area (left, top, right, bottom).
#[derive(Debug, PartialEq)]
struct Filled {
    maximized: bool,
    dpi: u32,
    overhang: Quad,
}

fn filled(window: Window, (x, y, w, h): Quad) -> Filled {
    let (wx, wy, ww, wh) = window.rect();
    Filled {
        maximized: window.is_maximized(),
        dpi: window.dpi(),
        overhang: (x - wx, y - wy, wx + ww - (x + w), wy + wh - (y + h)),
    }
}

/// Spec 05 창 동작: a maximized window moved to a monitor of another scale stays maximized
/// and fills that monitor, the way it fills the one it started on.
#[test]
fn a_maximized_window_moved_to_a_monitor_of_another_scale_stays_maximized_and_fits_it() {
    let screens = {
        let desk = Desktop::new("max-scales");
        desk.on(STEP, desktop::monitors)
    };
    // The saved spot is on the primary monitor, at the origin.
    let home = screens
        .iter()
        .find(|((x, y, _, _), _)| (*x, *y) == (0, 0))
        .copied();
    let Some(home) = home else {
        println!("건너뜀: 원점에 모니터가 없다 {screens:?}");
        return;
    };
    let mut visits: Vec<_> = screens
        .iter()
        .filter(|(_, d)| *d != home.1)
        .copied()
        .collect();
    if visits.is_empty() {
        println!("건너뜀: 배율이 다른 모니터가 둘 이상 있어야 한다 {screens:?}");
        return;
    }
    visits.push(home);

    let apart = Apart::new("max-scales");
    let (first, _) = folder_with_a_file(&apart, "one");
    let (second, second_name) = folder_with_a_file(&apart, "two");
    let (third, _) = folder_with_a_file(&apart, "three");
    std::fs::create_dir_all(&apart.state).expect("create the state folder");
    std::fs::write(
        apart.state.join("view-state.json"),
        csharp_view_state(&first, &second, &third, true),
    )
    .expect("write the state");
    let desk = Desktop::new("max-scales");
    let app = apart.launch(&desk, &[]);
    let window = showing(&desk, app.pid, &second_name).expect("the window comes up");
    let seen = desk.on(WHOLE, move || -> Result<_, String> {
        let uia = live_root(window).ok_or("no automation root")?;
        until("maximized", || window.is_maximized(), |m| *m)?;
        let work = |((x, y, _, _), _): (Quad, u32)| desktop::work_area((x, y));
        let at_home = filled(window, work(home));
        for monitor in visits {
            let (x, y, w, h) = work(monitor);
            // Where moving a maximized window to another monitor puts its corner.
            window.move_to(x - at_home.overhang.0, y - at_home.overhang.1);
            let overhang = rescaled(at_home.overhang, at_home.dpi, monitor.1);
            until(
                &format!("at {} dpi the maximized window", monitor.1),
                || filled(window, (x, y, w, h)),
                |f| f.maximized && f.dpi == monitor.1 && near(f.overhang, overhang),
            )?;
            let status = || {
                let name = uia
                    .names("status-left")
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                uia.rect("status-left", &name)
                    .map(|(_, top, _, height)| top + height)
                    .unwrap_or(0)
            };
            until(
                &format!("at {} dpi the status bar's bottom", monitor.1),
                status,
                |bottom| (y + h - bottom).abs() <= 2,
            )?;
            let max = uia
                .rect("caption-maximize", "")
                .ok_or("no maximize button")?;
            let hit = window.send(WM_NCHITTEST, 0, packed(middle(max)));
            if hit != HTMAXBUTTON {
                return Err(format!(
                    "at {} dpi the maximize button hits {hit}",
                    monitor.1
                ));
            }
        }
        Ok(())
    });
    apart.quit();
    assert_eq!(app.wait_exit(STEP), Some(0));
    seen.unwrap_or_else(|e| panic!("{e}"));
}
