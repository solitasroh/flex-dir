//! Spec 01 §14: settings model, defaults and the three resolve functions.
use flexdir_core::location::Location;
use flexdir_core::settings::{
    is_dark, restore_folder, start_folder, terminal_choice, Settings, StartMode, TerminalChoice,
    TerminalPreset, Theme,
};

fn at(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).expect("valid path")
}

fn opt(path: Option<&str>) -> Option<Location> {
    path.map(at)
}

#[test]
fn s01_14_1_defaults() {
    let s = Settings::default();
    assert_eq!(s.start_mode, StartMode::LastFolder);
    assert_eq!(s.start_folder, None);
    assert!(!s.show_hidden);
    assert_eq!(s.theme, Theme::System);
    assert_eq!(s.terminal, TerminalPreset::WindowsTerminal);
    assert_eq!(s.terminal_exe, None);
    assert_eq!(s.terminal_args, None);
}

/// §14.1: locations compare ignoring case, strings ordinally.
#[test]
fn s01_14_1_equality() {
    let fixed = |path: &str, exe: &str| Settings {
        start_mode: StartMode::Fixed,
        start_folder: Some(at(path)),
        terminal_exe: Some(exe.to_string()),
        ..Settings::default()
    };
    assert_eq!(fixed(r"C:\Work", "a.exe"), fixed(r"c:\work", "a.exe"));
    assert_ne!(fixed(r"C:\Work", "a.exe"), fixed(r"C:\Work", "A.exe"));
}

/// §14.2 ResolveIsDarkMode (theme, OS dark, dark)
#[rustfmt::skip]
const DARK: &[(Theme, bool, bool)] = &[
    (Theme::System, true, true),
    (Theme::System, false, false),
    (Theme::Light, true, false),
    (Theme::Light, false, false),
    (Theme::Dark, true, true),
    (Theme::Dark, false, true),
];

#[test]
fn s01_14_2_is_dark() {
    for &(theme, os_dark, dark) in DARK {
        assert_eq!(
            is_dark(theme, os_dark),
            dark,
            "{theme:?}, OS dark {os_dark}"
        );
    }
}

type Folder = Option<&'static str>;

/// §14.2 (mode, fixed folder, last, fallback, start, restore)
#[rustfmt::skip]
const FOLDERS: &[(StartMode, Folder, Folder, Folder, Folder, Folder)] = &[
    (StartMode::LastFolder, None, Some(r"C:\last"), Some(r"C:\home"), Some(r"C:\last"), Some(r"C:\last")),
    (StartMode::LastFolder, None, None, Some(r"C:\home"), Some(r"C:\home"), Some(r"C:\home")),
    (StartMode::LastFolder, None, None, None, None, None),
    (StartMode::Fixed, Some(r"C:\work"), Some(r"C:\last"), Some(r"C:\home"), Some(r"C:\work"), Some(r"C:\last")),
    (StartMode::Fixed, Some(r"C:\work"), None, Some(r"C:\home"), Some(r"C:\work"), Some(r"C:\work")),
    (StartMode::Fixed, None, Some(r"C:\last"), Some(r"C:\home"), Some(r"C:\last"), Some(r"C:\last")),
    (StartMode::Fixed, Some(r"C:\gone-yesterday"), None, Some(r"C:\home"), Some(r"C:\gone-yesterday"), Some(r"C:\gone-yesterday")),
];

#[test]
fn s01_14_2_start_and_restore_folder() {
    for &(mode, fixed, last, fallback, start, restore) in FOLDERS {
        let s = Settings {
            start_mode: mode,
            start_folder: opt(fixed),
            ..Settings::default()
        };
        let (last, fallback) = (opt(last), opt(fallback));
        let case = format!("{mode:?} {fixed:?} last {last:?} fallback {fallback:?}");
        assert_eq!(
            start_folder(&s, last.as_ref(), fallback.as_ref()),
            opt(start),
            "start: {case}"
        );
        assert_eq!(
            restore_folder(&s, last.as_ref(), fallback.as_ref()),
            opt(restore),
            "restore: {case}"
        );
    }
}

/// §14.2 ResolveTerminal: presets never carry the custom fields.
#[test]
fn s01_14_2_terminal_choice() {
    let with = |terminal, exe: Option<&str>, args: Option<&str>| Settings {
        terminal,
        terminal_exe: exe.map(str::to_string),
        terminal_args: args.map(str::to_string),
        ..Settings::default()
    };
    assert_eq!(
        terminal_choice(&with(
            TerminalPreset::Custom,
            Some("wezterm-gui.exe"),
            Some("start")
        )),
        TerminalChoice::Custom {
            exe: Some("wezterm-gui.exe".to_string()),
            args: Some("start".to_string())
        }
    );
    assert_eq!(
        terminal_choice(&with(TerminalPreset::Custom, None, None)),
        TerminalChoice::Custom {
            exe: None,
            args: None
        },
        "half-filled custom stays as is"
    );
    for p in [
        TerminalPreset::WindowsTerminal,
        TerminalPreset::PowerShell7,
        TerminalPreset::WindowsPowerShell,
        TerminalPreset::CommandPrompt,
        TerminalPreset::GitBash,
    ] {
        assert_eq!(
            terminal_choice(&with(p, Some("old.exe"), Some("--old"))),
            TerminalChoice::Preset(p),
            "old custom fields do not leak into {p:?}"
        );
    }
}
