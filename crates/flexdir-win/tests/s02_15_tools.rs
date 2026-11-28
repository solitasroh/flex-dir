//! Spec 02 §15 (finding VS Code and terminals) and §16 (launching them). Nothing is launched:
//! the command line is a pure function, and the real launch is only tried on missing files.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::cell::Cell;
use std::path::Path;

use flexdir_core::effect::LaunchOutcome;
use flexdir_core::error::ErrorKind;
use flexdir_core::location::Location;
use flexdir_core::settings::{TerminalChoice, TerminalPreset};
use flexdir_win::tools::{
    candidates, detect, find, find_with, launch, launch_outcome, unquote, Candidate, Hive,
    LaunchLine, Probe, Tool,
};
use flexdir_win::{Cancel, Halt};
use temp::{location, TempDir};

use Candidate::{AppPath, Below};
use Hive::{CurrentUser as Hkcu, LocalMachine as Hklm};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[rustfmt::skip]
const CANDIDATES: &[(Tool, &[Candidate])] = &[
    (Tool::Editor, &[AppPath(Hkcu, "code.exe"), AppPath(Hklm, "code.exe")]),
    (Tool::Terminal(TerminalPreset::WindowsTerminal), &[
        Below("LOCALAPPDATA", r"Microsoft\WindowsApps\wt.exe"),
        AppPath(Hkcu, "wt.exe"), AppPath(Hklm, "wt.exe")]),
    (Tool::Terminal(TerminalPreset::PowerShell7), &[
        AppPath(Hkcu, "pwsh.exe"), AppPath(Hklm, "pwsh.exe"),
        Below("ProgramFiles", r"PowerShell\7\pwsh.exe")]),
    (Tool::Terminal(TerminalPreset::WindowsPowerShell), &[
        Below("SystemRoot", r"System32\WindowsPowerShell\v1.0\powershell.exe")]),
    (Tool::Terminal(TerminalPreset::CommandPrompt), &[Below("SystemRoot", r"System32\cmd.exe")]),
    (Tool::Terminal(TerminalPreset::GitBash), &[
        Below("ProgramFiles", r"Git\git-bash.exe"),
        Below("ProgramW6432", r"Git\git-bash.exe"),
        Below("ProgramFiles(x86)", r"Git\git-bash.exe")]),
    (Tool::Terminal(TerminalPreset::Custom), &[]),
    // An undefined preset value cannot be written in Rust: the enum is closed.
];

#[test]
fn s02_15_candidate_order() {
    for &(tool, expected) in CANDIDATES {
        assert_eq!(candidates(tool), expected, "{tool:?}");
    }
}

#[rustfmt::skip]
const UNQUOTE: &[(&str, Option<&str>)] = &[
    (r#""C:\Users\u\Code\Code.exe""#, Some(r"C:\Users\u\Code\Code.exe")),
    (r"  C:\a.exe  ", Some(r"C:\a.exe")),
    ("", None),
    ("   ", None),
    // Derived from code: Trim, then every quote at both ends, then Trim again.
    (r#"  " C:\a b\c.exe "  "#, Some(r"C:\a b\c.exe")),
    (r#""""#, None),
];

#[test]
fn s02_15_values_are_trimmed_and_unquoted() {
    for &(raw, path) in UNQUOTE {
        assert_eq!(unquote(raw).as_deref(), path, "{raw:?}");
    }
}

/// A machine: App Paths values, environment variables and existing files.
struct Machine {
    app_paths: &'static [(Hive, &'static str, &'static str)],
    env: &'static [(&'static str, &'static str)],
    files: &'static [&'static str],
}

const BARE: Machine = Machine {
    app_paths: &[],
    env: &[],
    files: &[],
};

fn on(m: &Machine, tool: Tool) -> Option<String> {
    let app_path = |hive: Hive, exe: &str| {
        m.app_paths
            .iter()
            .find(|(h, e, _)| *h == hive && *e == exe)
            .map(|(_, _, v)| v.to_string())
    };
    let env = |var: &str| {
        m.env
            .iter()
            .find(|(n, _)| *n == var)
            .map(|(_, v)| v.to_string())
    };
    let exists = |path: &str| m.files.contains(&path);
    let probe = Probe {
        app_path: &app_path,
        env: &env,
        exists: &exists,
    };
    find_with(tool, &probe, &Cancel::new()).unwrap()
}

const EDITOR: Tool = Tool::Editor;
const WT: Tool = Tool::Terminal(TerminalPreset::WindowsTerminal);
const PWSH: Tool = Tool::Terminal(TerminalPreset::PowerShell7);
const GIT: Tool = Tool::Terminal(TerminalPreset::GitBash);

#[rustfmt::skip]
const FIND: &[(&str, Machine, Tool, Option<&str>)] = &[
    ("HKCU wins over HKLM", Machine {
        app_paths: &[(Hkcu, "code.exe", r"C:\u\Code.exe"), (Hklm, "code.exe", r"C:\m\Code.exe")],
        files: &[r"C:\u\Code.exe", r"C:\m\Code.exe"], ..BARE }, EDITOR, Some(r"C:\u\Code.exe")),
    ("in the registry but no file", Machine {
        app_paths: &[(Hkcu, "code.exe", r"C:\gone\Code.exe")], ..BARE }, EDITOR, None),
    ("HKCU file gone falls to HKLM", Machine {
        app_paths: &[(Hkcu, "code.exe", r"C:\gone\Code.exe"), (Hklm, "code.exe", r"C:\m\Code.exe")],
        files: &[r"C:\m\Code.exe"], ..BARE }, EDITOR, Some(r"C:\m\Code.exe")),
    ("PATH is never looked at", Machine {
        env: &[("PATH", r"C:\bin")], files: &[r"C:\bin\code.exe"], ..BARE }, EDITOR, None),
    ("quoted value", Machine {
        app_paths: &[(Hkcu, "code.exe", r#""C:\u\Code.exe""#)],
        files: &[r"C:\u\Code.exe"], ..BARE }, EDITOR, Some(r"C:\u\Code.exe")),
    ("unreadable registry: no editor", BARE, EDITOR, None),
    ("unreadable registry: pwsh falls to ProgramFiles", Machine {
        env: &[("ProgramFiles", r"C:\Program Files")],
        files: &[r"C:\Program Files\PowerShell\7\pwsh.exe"], ..BARE }, PWSH, Some(r"C:\Program Files\PowerShell\7\pwsh.exe")),
    ("file check fails: none", Machine {
        app_paths: &[(Hkcu, "code.exe", r"C:\u\Code.exe")], ..BARE }, EDITOR, None),
    ("no WindowsApps alias: App Paths", Machine {
        env: &[("LOCALAPPDATA", r"C:\u\AppData\Local")],
        app_paths: &[(Hklm, "wt.exe", r"C:\wt\wt.exe")],
        files: &[r"C:\wt\wt.exe"] }, WT, Some(r"C:\wt\wt.exe")),
    ("WindowsApps alias first", Machine {
        env: &[("LOCALAPPDATA", r"C:\u\AppData\Local")],
        app_paths: &[(Hkcu, "wt.exe", r"C:\wt\wt.exe")],
        files: &[r"C:\wt\wt.exe", r"C:\u\AppData\Local\Microsoft\WindowsApps\wt.exe"] }, WT, Some(r"C:\u\AppData\Local\Microsoft\WindowsApps\wt.exe")),
    ("git bash in ProgramFiles", Machine {
        env: &[("ProgramFiles", r"C:\PF"), ("ProgramW6432", r"C:\PW"), ("ProgramFiles(x86)", r"C:\PX")],
        files: &[r"C:\PF\Git\git-bash.exe", r"C:\PW\Git\git-bash.exe"], ..BARE }, GIT, Some(r"C:\PF\Git\git-bash.exe")),
    ("git bash falls to ProgramW6432", Machine {
        env: &[("ProgramFiles", r"C:\PF"), ("ProgramW6432", r"C:\PW"), ("ProgramFiles(x86)", r"C:\PX")],
        files: &[r"C:\PW\Git\git-bash.exe", r"C:\PX\Git\git-bash.exe"], ..BARE }, GIT, Some(r"C:\PW\Git\git-bash.exe")),
    ("git bash falls to ProgramFiles(x86)", Machine {
        env: &[("ProgramW6432", r"C:\PW"), ("ProgramFiles(x86)", r"C:\PX")],
        files: &[r"C:\PX\Git\git-bash.exe"], ..BARE }, GIT, Some(r"C:\PX\Git\git-bash.exe")),
    ("git bash without the three variables", Machine {
        files: &[r"Git\git-bash.exe", r"\Git\git-bash.exe"], ..BARE }, GIT, None),
    // Derived from code (Path.Combine): a root ending in a separator gets no second one.
    ("variable ending in a separator", Machine {
        env: &[("SystemRoot", r"C:\Windows\")],
        files: &[r"C:\Windows\System32\cmd.exe"], ..BARE },
        Tool::Terminal(TerminalPreset::CommandPrompt), Some(r"C:\Windows\System32\cmd.exe")),
];

#[test]
fn s02_15_first_present_candidate_wins() {
    for (name, machine, tool, expected) in FIND {
        assert_eq!(on(machine, *tool).as_deref(), *expected, "{name}");
    }
}

fn counting_probe(lookups: &Cell<u32>, test: impl FnOnce(&Probe)) {
    let app_path = |_: Hive, _: &str| {
        lookups.set(lookups.get() + 1);
        None
    };
    let env = |_: &str| None;
    let exists = |_: &str| true;
    test(&Probe {
        app_path: &app_path,
        env: &env,
        exists: &exists,
    });
}

#[test]
fn s02_15_custom_asks_nothing() {
    let lookups = Cell::new(0);
    counting_probe(&lookups, |probe| {
        let found = find_with(
            Tool::Terminal(TerminalPreset::Custom),
            probe,
            &Cancel::new(),
        );
        assert_eq!(found, Ok(None));
    });
    assert_eq!(lookups.get(), 0);
}

#[test]
fn s02_15_nothing_is_cached() {
    let lookups = Cell::new(0);
    counting_probe(&lookups, |probe| {
        find_with(Tool::Editor, probe, &Cancel::new()).unwrap();
        find_with(Tool::Editor, probe, &Cancel::new()).unwrap();
    });
    assert_eq!(lookups.get(), 4);
}

#[test]
fn s02_15_cancel_is_seen_between_candidates() {
    let cancel = Cancel::new();
    let lookups = Cell::new(0);
    let app_path = |_: Hive, _: &str| {
        lookups.set(lookups.get() + 1);
        cancel.cancel();
        None
    };
    let (env, exists) = (|_: &str| None, |_: &str| true);
    let probe = Probe {
        app_path: &app_path,
        env: &env,
        exists: &exists,
    };
    assert_eq!(
        find_with(Tool::Editor, &probe, &cancel),
        Err(Halt::Cancelled)
    );
    assert_eq!(lookups.get(), 1);
}

#[test]
fn s02_15_the_real_command_prompt_is_found() {
    let found = find(
        Tool::Terminal(TerminalPreset::CommandPrompt),
        &Cancel::new(),
    )
    .unwrap()
    .expect("cmd.exe on this machine");
    assert!(found.to_ascii_lowercase().ends_with(r"\cmd.exe"), "{found}");
    assert!(Path::new(&found).is_file(), "{found}");
}

#[test]
fn s02_15_whatever_the_real_registry_gives_is_an_existing_file() {
    for &(tool, _) in CANDIDATES {
        if let Some(found) = find(tool, &Cancel::new()).unwrap() {
            assert!(Path::new(&found).is_file(), "{tool:?} {found}");
        }
    }
}

#[test]
fn s02_15_a_cancelled_token_finds_nothing() {
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(find(Tool::Editor, &cancel), Err(Halt::Cancelled));
}

#[rustfmt::skip]
const CUSTOM: &[(Option<&str>, Option<&str>)] = &[
    (Some(r"C:\tools\term.exe"), Some(r"C:\tools\term.exe")),
    (Some("   "), None),
    (Some(""), None),
    (None, None),
];

#[test]
fn s03_22_1_a_custom_terminal_is_taken_as_written() {
    for &(exe, expected) in CUSTOM {
        let choice = TerminalChoice::Custom {
            exe: exe.map(str::to_owned),
            args: None,
        };
        let (_, terminal) = detect(&choice, &Cancel::new()).unwrap();
        assert_eq!(terminal.as_deref(), expected, "{exe:?}");
    }
}

#[rustfmt::skip]
const LINES: &[(&str, &str, &str, &str, &str)] = &[
    (r"C:\Program Files\WindowsApps\wt.exe", r#"-d "C:\Temp\a b""#, r"C:\Temp",
     r#""C:\Program Files\WindowsApps\wt.exe" -d "C:\Temp\a b""#, r"C:\Temp"),
    (r"C:\x\cmd.exe", "", r"\\10.10.10.23\home", r#""C:\x\cmd.exe""#, r"\\10.10.10.23\home"),
    // B-3 as it is today: a drive root's `\"` reaches the program unescaped.
    (r"C:\x\Code.exe", r#""C:\""#, r"C:\", r#""C:\x\Code.exe" "C:\""#, r"C:\"),
    // Derived from .NET's command line: an already quoted name is not quoted again.
    (r#""C:\x\a.exe""#, "-v", r"C:\Temp", r#""C:\x\a.exe" -v"#, r"C:\Temp"),
    // Derived from .NET's command line: the file name is trimmed.
    (r"  C:\x\a.exe ", "", r"C:\Temp", r#""C:\x\a.exe""#, r"C:\Temp"),
];

#[test]
fn s02_16_command_line_and_working_directory() {
    for &(exe, args, cwd, line, dir) in LINES {
        let cwd = Location::parse(&wide(cwd)).unwrap();
        let l = LaunchLine::new(exe, &wide(args), &cwd);
        assert_eq!(String::from_utf16(&l.command_line).unwrap(), line, "{exe}");
        assert_eq!(l.directory.to_display(), dir, "{exe}");
    }
}

#[rustfmt::skip]
const OUTCOMES: &[(u32, ErrorKind)] = &[
    (2, ErrorKind::NotFound),
    (3, ErrorKind::NotFound),
    (5, ErrorKind::AccessDenied),
    (1223, ErrorKind::Unknown),
    // Success is None on this port, so a failure with code 0 is Unknown.
    (0, ErrorKind::Unknown),
    // Derived from code: the general table decides the rest.
    (193, ErrorKind::Unknown),
    (21, ErrorKind::DeviceNotReady),
];

#[test]
fn s02_16_failure_codes() {
    for &(code, kind) in OUTCOMES {
        assert_eq!(launch_outcome(code), LaunchOutcome::Failed(kind), "{code}");
    }
}

#[test]
fn s02_16_a_blank_executable_is_not_found_without_trying() {
    let dir = TempDir::new("launch-blank");
    for exe in ["", "   "] {
        assert_eq!(
            launch(exe, &[], &dir.location(), &Cancel::new()),
            Ok(LaunchOutcome::Failed(ErrorKind::NotFound)),
            "{exe:?}"
        );
    }
}

#[test]
fn s02_16_a_missing_executable_is_not_found() {
    let dir = TempDir::new("launch-missing");
    let exe = dir.path().join("flexdir-missing.exe");
    assert_eq!(
        launch(
            exe.to_str().unwrap(),
            &[],
            &location(dir.path()),
            &Cancel::new()
        ),
        Ok(LaunchOutcome::Failed(ErrorKind::NotFound))
    );
}

#[test]
fn s02_16_a_cancelled_token_launches_nothing() {
    let dir = TempDir::new("launch-cancel");
    let cancel = Cancel::new();
    cancel.cancel();
    let exe = dir.path().join("flexdir-missing.exe");
    assert_eq!(
        launch(exe.to_str().unwrap(), &[], &dir.location(), &cancel),
        Err(Halt::Cancelled)
    );
}
