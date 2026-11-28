//! Settings model and the one table that drives the settings.json codec and the reaction to a
//! change. Spec 01 §14-§15, 02 §19.3, 04 §9.
use crate::location::Location;
use crate::persist::fields::{bool_of, parse_enum, text_of, trim};
use crate::persist::json::{self, Malformed, Value};
use crate::text::WStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMode {
    LastFolder,
    Fixed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalPreset {
    WindowsTerminal,
    PowerShell7,
    WindowsPowerShell,
    CommandPrompt,
    GitBash,
    Custom,
}

/// (value, JSON name, settings panel label) in C# declaration order: a numeric string in the
/// file is an index into this table.
pub const START_MODES: &[(StartMode, &str, &str)] = &[
    (StartMode::LastFolder, "LastFolder", "마지막에 보던 폴더"),
    (StartMode::Fixed, "Fixed", "정해 둔 폴더"),
];
pub const THEMES: &[(Theme, &str, &str)] = &[
    (Theme::System, "System", "시스템 설정 사용"),
    (Theme::Light, "Light", "라이트"),
    (Theme::Dark, "Dark", "다크"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub start_mode: StartMode,
    pub start_folder: Option<Location>,
    pub show_hidden: bool,
    pub theme: Theme,
    pub terminal: TerminalPreset,
    pub terminal_exe: Option<String>,
    pub terminal_args: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_mode: StartMode::LastFolder,
            start_folder: None,
            show_hidden: false,
            theme: Theme::System,
            terminal: TerminalPreset::WindowsTerminal,
            terminal_exe: None,
            terminal_args: None,
        }
    }
}

/// What the workspace must do after a setting changes. Declared per row, applied in one
/// place (`update::settings::react`), so a new setting never needs a new broadcast path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    None,
    /// Push policy to every tab, refresh visible active tabs, reread tree (spec 04 §9.3).
    HiddenPolicy,
    /// Push terminal choice to every tab; tabs redetect when it changed (spec 04 §9.4).
    Terminal,
    Theme,
}

/// One row = one persisted field. Order of rows = field order in settings.json.
pub struct SettingSpec {
    pub json_key: &'static str,
    /// Sets the field from one occurrence of its member, the default when the value does not
    /// parse. A wrong JSON type fails the whole file, as System.Text.Json does (spec 02 §19.3).
    pub decode: fn(&Value, &mut Settings) -> Result<(), Malformed>,
    pub encode: fn(&Settings) -> Value,
    pub reaction: Reaction,
}

pub const SETTINGS: &[SettingSpec] = &[
    SettingSpec {
        json_key: "startMode",
        decode: |v, s| {
            let names: Vec<&str> = START_MODES.iter().map(|r| r.1).collect();
            let value = text_of(v)?.and_then(|t| parse_enum(t, &names));
            // An undefined number (`"5"`) behaves as LastFolder in C#: only Fixed is tested for.
            s.start_mode = value
                .and_then(|i| START_MODES.get(usize::try_from(i).ok()?))
                .map_or(StartMode::LastFolder, |r| r.0);
            Ok(())
        },
        encode: |s| json::string(START_MODES.iter().find(|r| r.0 == s.start_mode).unwrap().1),
        reaction: Reaction::None,
    },
    SettingSpec {
        json_key: "startFolder",
        decode: |v, s| {
            s.start_folder = text_of(v)?.and_then(|t| Location::parse(t).ok());
            Ok(())
        },
        encode: |s| {
            s.start_folder
                .as_ref()
                .map_or(Value::Null, |l| Value::String(l.display().units().to_vec()))
        },
        reaction: Reaction::None,
    },
    SettingSpec {
        json_key: "showHiddenItems",
        decode: |v, s| {
            s.show_hidden = bool_of(v)?.unwrap_or(false);
            Ok(())
        },
        encode: |s| Value::Bool(s.show_hidden),
        reaction: Reaction::HiddenPolicy,
    },
    SettingSpec {
        json_key: "theme",
        decode: |v, s| {
            let names: Vec<&str> = THEMES.iter().map(|r| r.1).collect();
            let value = text_of(v)?.and_then(|t| parse_enum(t, &names));
            // An undefined number (`"99"`) draws as System in C#: the dark switch's default arm.
            s.theme = value
                .and_then(|i| THEMES.get(usize::try_from(i).ok()?))
                .map_or(Theme::System, |r| r.0);
            Ok(())
        },
        encode: |s| json::string(THEMES.iter().find(|r| r.0 == s.theme).unwrap().1),
        reaction: Reaction::Theme,
    },
    SettingSpec {
        json_key: "terminalPreset",
        decode: |v, s| {
            let names: Vec<&str> = PRESETS.iter().map(|p| p.json).collect();
            let value = text_of(v)?.and_then(|t| parse_enum(t, &names));
            s.terminal = value
                .and_then(|i| PRESETS.get(usize::try_from(i).ok()?))
                .map_or(TerminalPreset::WindowsTerminal, |p| p.preset);
            Ok(())
        },
        encode: |s| json::string(preset(s.terminal).json),
        reaction: Reaction::Terminal,
    },
    SettingSpec {
        json_key: "terminalExecutable",
        decode: |v, s| {
            s.terminal_exe = text_of(v)?.and_then(non_blank);
            Ok(())
        },
        encode: |s| encode_non_blank(s.terminal_exe.as_deref()),
        reaction: Reaction::Terminal,
    },
    SettingSpec {
        json_key: "terminalArguments",
        decode: |v, s| {
            s.terminal_args = text_of(v)?.and_then(non_blank);
            Ok(())
        },
        encode: |s| encode_non_blank(s.terminal_args.as_deref()),
        reaction: Reaction::Terminal,
    },
];

/// .NET `IsNullOrWhiteSpace` folds to "not set" on read and on write (spec 02 §19.3).
fn non_blank(t: &[u16]) -> Option<String> {
    (!trim(t).is_empty()).then(|| String::from_utf16_lossy(t))
}

fn encode_non_blank(s: Option<&str>) -> Value {
    let units: Vec<u16> = s.unwrap_or_default().encode_utf16().collect();
    if trim(&units).is_empty() {
        Value::Null
    } else {
        Value::String(units)
    }
}

/// Spec 01 §14.2.
pub fn is_dark(theme: Theme, os_dark: bool) -> bool {
    match theme {
        Theme::System => os_dark,
        Theme::Light => false,
        Theme::Dark => true,
    }
}

/// A pane's or new tab's folder (spec 01 §14.2). Existence is not checked here.
pub fn start_folder(
    s: &Settings,
    last: Option<&Location>,
    fallback: Option<&Location>,
) -> Option<Location> {
    match (&s.start_mode, &s.start_folder) {
        (StartMode::Fixed, Some(fixed)) => Some(fixed.clone()),
        _ => last.or(fallback).cloned(),
    }
}

/// A restored tab's folder: memory beats Fixed, or the active tab's folder would be lost
/// for good on the next save (spec 01 §14.2).
pub fn restore_folder(
    s: &Settings,
    last: Option<&Location>,
    fallback: Option<&Location>,
) -> Option<Location> {
    last.cloned().or_else(|| start_folder(s, None, fallback))
}

/// Terminal as the pane carries it: presets drop the custom fields (spec 01 §14.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalChoice {
    Preset(TerminalPreset),
    Custom {
        exe: Option<String>,
        args: Option<String>,
    },
}

pub fn terminal_choice(s: &Settings) -> TerminalChoice {
    match s.terminal {
        TerminalPreset::Custom => TerminalChoice::Custom {
            exe: s.terminal_exe.clone(),
            args: s.terminal_args.clone(),
        },
        p => TerminalChoice::Preset(p),
    }
}

/// Preset table (spec 01 §15.1) in C# declaration order: exe file name, argument template,
/// label. Custom's exe and arguments come from the settings.
pub struct PresetSpec {
    pub preset: TerminalPreset,
    pub json: &'static str,
    pub exe: &'static str,
    pub args: &'static str,
    pub label: &'static str,
}

#[rustfmt::skip]
pub const PRESETS: &[PresetSpec] = &[
    PresetSpec { preset: TerminalPreset::WindowsTerminal, json: "WindowsTerminal", exe: "wt.exe", args: "-d \"{path}\"", label: "Windows Terminal" },
    PresetSpec { preset: TerminalPreset::PowerShell7, json: "PowerShell7", exe: "pwsh.exe", args: "-NoLogo -WorkingDirectory \"{path}\"", label: "PowerShell 7" },
    PresetSpec { preset: TerminalPreset::WindowsPowerShell, json: "WindowsPowerShell", exe: "powershell.exe", args: "", label: "Windows PowerShell" },
    PresetSpec { preset: TerminalPreset::CommandPrompt, json: "CommandPrompt", exe: "cmd.exe", args: "", label: "명령 프롬프트" },
    PresetSpec { preset: TerminalPreset::GitBash, json: "GitBash", exe: "git-bash.exe", args: "", label: "Git Bash" },
    PresetSpec { preset: TerminalPreset::Custom, json: "Custom", exe: "", args: "", label: "사용자 지정" },
];

/// (executable file name, argument template) to launch; a half-filled custom gives empty
/// strings and a disabled button, never an error (spec 01 §15.1).
pub fn terminal_command(choice: &TerminalChoice) -> (&str, &str) {
    match choice {
        TerminalChoice::Preset(p) => (preset(*p).exe, preset(*p).args),
        TerminalChoice::Custom { exe, args } => (
            exe.as_deref().unwrap_or_default(),
            args.as_deref().unwrap_or_default(),
        ),
    }
}

pub fn preset(p: TerminalPreset) -> &'static PresetSpec {
    PRESETS
        .iter()
        .find(|s| s.preset == p)
        .expect("every preset has a row")
}

/// `{path}` -> display path, case-sensitive, no added quotes; blank template -> empty
/// (spec 01 §15.2). UTF-16 because the folder may hold unpaired surrogates.
pub fn format_args(template: Option<&str>, folder: &Location) -> WStr {
    let template: Vec<u16> = template.unwrap_or_default().encode_utf16().collect();
    if trim(&template).is_empty() {
        return WStr::default();
    }
    let token: Vec<u16> = "{path}".encode_utf16().collect();
    let path = folder.display();
    let mut out = Vec::with_capacity(template.len());
    let mut rest = template.as_slice();
    while !rest.is_empty() {
        if rest.starts_with(&token) {
            out.extend_from_slice(path.units());
            rest = &rest[token.len()..];
        } else {
            out.push(rest[0]);
            rest = &rest[1..];
        }
    }
    WStr::from(out)
}
