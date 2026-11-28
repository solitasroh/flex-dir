//! Spec 01 §15: terminal presets and `{path}` substitution. §15.3 (`CanRunAt`) belongs to
//! `location::Caps::can_run_tools` and is tested with location.
use flexdir_core::location::Location;
use flexdir_core::settings::{
    format_args, preset, terminal_command, TerminalChoice, TerminalPreset, PRESETS,
};

fn at(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).expect("valid path")
}

/// §15.1 in declaration order (preset, exe, argument template, label)
#[rustfmt::skip]
const TABLE: &[(TerminalPreset, &str, &str, &str)] = &[
    (TerminalPreset::WindowsTerminal, "wt.exe", "-d \"{path}\"", "Windows Terminal"),
    (TerminalPreset::PowerShell7, "pwsh.exe", "-NoLogo -WorkingDirectory \"{path}\"", "PowerShell 7"),
    (TerminalPreset::WindowsPowerShell, "powershell.exe", "", "Windows PowerShell"),
    (TerminalPreset::CommandPrompt, "cmd.exe", "", "명령 프롬프트"),
    (TerminalPreset::GitBash, "git-bash.exe", "", "Git Bash"),
    // Custom takes exe and arguments from the settings, so its row holds none.
    (TerminalPreset::Custom, "", "", "사용자 지정"),
];

#[test]
fn s01_15_1_presets() {
    assert_eq!(PRESETS.len(), TABLE.len(), "one row per preset");
    for (row, &(p, exe, args, label)) in PRESETS.iter().zip(TABLE) {
        assert_eq!(row.preset, p, "declaration order");
        let spec = preset(p);
        assert_eq!(
            (spec.exe, spec.args, spec.label),
            (exe, args, label),
            "{p:?}"
        );
    }
}

/// §15.2 FormatArguments (template, folder, result)
#[rustfmt::skip]
const ARGS: &[(Option<&str>, &str, &str)] = &[
    (Some("-d \"{path}\""), r"C:\Temp", r#"-d "C:\Temp""#),
    // One spec row: null, "" and blank all give "".
    (None, r"C:\Temp", ""),
    (Some(""), r"C:\Temp", ""),
    (Some("  "), r"C:\Temp", ""),
    (Some("--a {path} --b {path}"), r"C:\Temp", r"--a C:\Temp --b C:\Temp"),
    (Some("{PATH}"), r"C:\Temp", "{PATH}"),
    (Some("-NoLogo"), r"C:\Temp", "-NoLogo"),
    (Some("{path}"), r"\\10.10.10.23\home", r"\\10.10.10.23\home"),
    // Derived from code: the display form is used, never the `\\?\` internal value.
    (Some("{path}"), r"\\?\C:\Temp\..\x", r"C:\x"),
];

#[test]
fn s01_15_2_format_args() {
    for &(template, folder, result) in ARGS {
        assert_eq!(
            format_args(template, &at(folder)).to_display(),
            result,
            "{template:?} at {folder}"
        );
    }
}

/// A folder name the file system gave with an unpaired surrogate reaches the command line
/// unchanged (the result is UTF-16 for `CreateProcessW`).
#[test]
fn s01_15_2_format_args_keeps_utf16() {
    let mut units: Vec<u16> = r"C:\a".encode_utf16().collect();
    units.push(0xD800);
    let folder = Location::parse(&units).expect("valid path");
    assert_eq!(
        format_args(Some("{path}"), &folder).units(),
        units.as_slice()
    );
}

/// §15.1 what gets launched (choice, exe, argument template), `ExternalToolCommandTests.Resolve_*`.
#[test]
fn s01_15_1_terminal_command() {
    for &(p, exe, args, _) in &TABLE[..5] {
        assert_eq!(
            terminal_command(&TerminalChoice::Preset(p)),
            (exe, args),
            "{p:?}"
        );
    }
    let custom = TerminalChoice::Custom {
        exe: Some("wezterm-gui.exe".to_string()),
        args: Some("start --cwd \"{path}\"".to_string()),
    };
    assert_eq!(
        terminal_command(&custom),
        ("wezterm-gui.exe", "start --cwd \"{path}\"")
    );
    let empty = TerminalChoice::Custom {
        exe: None,
        args: None,
    };
    assert_eq!(terminal_command(&empty), ("", ""), "half-filled custom");
}
