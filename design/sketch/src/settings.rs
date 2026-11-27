//! Settings model and the one table that drives the settings.json codec, the settings
//! panel and the reaction to a change. Spec 01 §14-§15, 02 §19.3, 04 §9-§10.
use crate::location::Location;
use crate::persist::json::Value;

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

#[derive(Clone, Copy, Debug)]
pub enum Widget {
    Radio(&'static [(&'static str, &'static str)]), // (json value, label)
    Check(&'static str),
    /// Committed on focus loss; error text from the decoder's rejection.
    Text { enabled_when: fn(&Settings) -> bool },
    Combo(&'static [(&'static str, &'static str)]),
}

/// One row = one persisted field. Order of rows = field order in settings.json.
pub struct SettingSpec {
    pub json_key: &'static str,
    pub section: &'static str,
    pub widget: Widget,
    /// Lenient per-field decode; `None` = keep default. A type mismatch is reported by the
    /// JSON layer as a whole-file failure, matching System.Text.Json (spec 02 §19.3).
    pub decode: fn(&Value, &mut Settings) -> Option<()>,
    pub encode: fn(&Settings) -> Value,
    pub reaction: Reaction,
}

pub const SETTINGS: &[SettingSpec] = &[
    // rows: startMode, startFolder, showHiddenItems, theme, terminalPreset,
    //       terminalExecutable, terminalArguments — bodies omitted in the sketch.
];

/// Spec 01 §14.2.
pub fn is_dark(theme: Theme, os_dark: bool) -> bool {
    match theme {
        Theme::System => os_dark,
        Theme::Light => false,
        Theme::Dark => true,
    }
}

pub fn start_folder(s: &Settings, last: Option<&Location>, fallback: Option<&Location>) -> Option<Location> {
    todo!()
}

pub fn restore_folder(s: &Settings, last: Option<&Location>, fallback: Option<&Location>) -> Option<Location> {
    todo!("memory beats Fixed (spec 01 §14.2)")
}

/// Terminal as the pane carries it: presets drop the custom fields (spec 01 §14.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalChoice {
    Preset(TerminalPreset),
    Custom { exe: Option<String>, args: Option<String> },
}

pub fn terminal_choice(s: &Settings) -> TerminalChoice {
    todo!()
}

/// Preset table (spec 01 §15.1): exe file name, argument template, label.
pub struct PresetSpec {
    pub preset: TerminalPreset,
    pub json: &'static str,
    pub exe: &'static str,
    pub args: &'static str,
    pub label: &'static str,
}

pub const PRESETS: &[PresetSpec] = &[
    PresetSpec { preset: TerminalPreset::WindowsTerminal, json: "WindowsTerminal", exe: "wt.exe", args: "-d \"{path}\"", label: "Windows Terminal" },
    PresetSpec { preset: TerminalPreset::PowerShell7, json: "PowerShell7", exe: "pwsh.exe", args: "-NoLogo -WorkingDirectory \"{path}\"", label: "PowerShell 7" },
    PresetSpec { preset: TerminalPreset::WindowsPowerShell, json: "WindowsPowerShell", exe: "powershell.exe", args: "", label: "Windows PowerShell" },
    PresetSpec { preset: TerminalPreset::CommandPrompt, json: "CommandPrompt", exe: "cmd.exe", args: "", label: "명령 프롬프트" },
    PresetSpec { preset: TerminalPreset::GitBash, json: "GitBash", exe: "git-bash.exe", args: "", label: "Git Bash" },
    PresetSpec { preset: TerminalPreset::Custom, json: "Custom", exe: "", args: "", label: "사용자 지정" },
];

/// `{path}` -> display path, case-sensitive, no added quotes (spec 01 §15.2).
pub fn format_args(template: Option<&str>, folder: &Location) -> String {
    todo!()
}
