//! Finding VS Code and the terminals, and launching them. Spec 02 §15-§16.
//!
//! Registry, environment and file checks only; nothing is cached (the window asks again each
//! time it is shown). Runs on the worker pool: a redirected `%ProgramFiles%` can block.
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};

use flexdir_core::effect::LaunchOutcome;
use flexdir_core::error::{classify, ErrorKind};
use flexdir_core::location::Location;
use flexdir_core::settings::{TerminalChoice, TerminalPreset};
use flexdir_core::text::WStr;

use crate::{code_of, os_path, until_nul, Cancel, Halt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Editor,
    Terminal(TerminalPreset),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Candidate {
    /// The default value of `{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}`.
    AppPath(Hive, &'static str),
    /// `%var%\rest`; skipped when the variable is unset or empty.
    Below(&'static str, &'static str),
}

use Candidate::{AppPath, Below};
use Hive::{CurrentUser as Hkcu, LocalMachine as Hklm};

/// HKCU first: a per-user VS Code leaves nothing in HKLM. No PATH fallback for the editor: the
/// `code` shell wrapper on PATH must not light the button once App Paths is gone.
pub fn candidates(tool: Tool) -> &'static [Candidate] {
    match tool {
        Tool::Editor => &[AppPath(Hkcu, "code.exe"), AppPath(Hklm, "code.exe")],
        // The Store alias comes first; App Paths is secondary for wt.
        Tool::Terminal(TerminalPreset::WindowsTerminal) => &[
            Below("LOCALAPPDATA", r"Microsoft\WindowsApps\wt.exe"),
            AppPath(Hkcu, "wt.exe"),
            AppPath(Hklm, "wt.exe"),
        ],
        Tool::Terminal(TerminalPreset::PowerShell7) => &[
            AppPath(Hkcu, "pwsh.exe"),
            AppPath(Hklm, "pwsh.exe"),
            Below("ProgramFiles", r"PowerShell\7\pwsh.exe"),
        ],
        Tool::Terminal(TerminalPreset::WindowsPowerShell) => &[Below(
            "SystemRoot",
            r"System32\WindowsPowerShell\v1.0\powershell.exe",
        )],
        Tool::Terminal(TerminalPreset::CommandPrompt) => {
            &[Below("SystemRoot", r"System32\cmd.exe")]
        }
        // git-bash leaves no App Paths entry.
        Tool::Terminal(TerminalPreset::GitBash) => &[
            Below("ProgramFiles", r"Git\git-bash.exe"),
            Below("ProgramW6432", r"Git\git-bash.exe"),
            Below("ProgramFiles(x86)", r"Git\git-bash.exe"),
        ],
        // A path the user typed is input, not something to find (and silently correct).
        Tool::Terminal(TerminalPreset::Custom) => &[],
    }
}

/// .NET `value.Trim().Trim('"').Trim()`; `None` when nothing is left.
pub fn unquote(raw: &str) -> Option<String> {
    let path = raw.trim().trim_matches('"').trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// The three things a lookup touches. Each answers "nothing" for a failure of its own, so one
/// locked hive moves on to the next candidate instead of ending the search.
pub struct Probe<'a> {
    pub app_path: &'a dyn Fn(Hive, &str) -> Option<String>,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub exists: &'a dyn Fn(&str) -> bool,
}

/// The first candidate whose file exists; `None` is an answer, not an error.
pub fn find_with(tool: Tool, probe: &Probe, cancel: &Cancel) -> Result<Option<String>, Halt> {
    for candidate in candidates(tool) {
        cancel.check()?;
        let raw = match *candidate {
            AppPath(hive, exe) => (probe.app_path)(hive, exe),
            Below(var, rest) => (probe.env)(var)
                .filter(|root| !root.is_empty())
                .map(|root| combine(&root, rest)),
        };
        if let Some(path) = raw.as_deref().and_then(unquote) {
            if (probe.exists)(&path) {
                return Ok(Some(path));
            }
        }
    }
    cancel.check()?;
    Ok(None)
}

pub fn find(tool: Tool, cancel: &Cancel) -> Result<Option<String>, Halt> {
    let probe = Probe {
        app_path: &app_path,
        env: &|var| std::env::var_os(var).map(|v| v.to_string_lossy().into_owned()),
        exists: &is_file,
    };
    find_with(tool, &probe, cancel)
}

/// `(editor, terminal)` for one detection (spec 03 §22.1). A custom terminal is the executable
/// the user typed, blank meaning none; only the chosen preset is looked for.
pub fn detect(
    terminal: &TerminalChoice,
    cancel: &Cancel,
) -> Result<(Option<String>, Option<String>), Halt> {
    let editor = find(Tool::Editor, cancel)?;
    let terminal = match terminal {
        TerminalChoice::Custom { exe, .. } => exe.clone().filter(|e| !e.trim().is_empty()),
        TerminalChoice::Preset(p) => find(Tool::Terminal(*p), cancel)?,
    };
    Ok((editor, terminal))
}

/// .NET `Path.Combine` for a relative tail: one separator between, none added after one.
fn combine(root: &str, rest: &str) -> String {
    if root.ends_with(['\\', '/']) {
        format!("{root}{rest}")
    } else {
        format!("{root}\\{rest}")
    }
}

/// `REG_EXPAND_SZ` comes back expanded, as .NET's `Registry.GetValue` gives it; other types
/// are not a path.
fn app_path(hive: Hive, exe: &str) -> Option<String> {
    let key: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}")
        .encode_utf16()
        .chain([0])
        .collect();
    let hive = match hive {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    };
    let mut size = 0u32;
    if read_default(hive, &key, None, &mut size) != ERROR_SUCCESS || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    size = (buf.len() * 2) as u32;
    if read_default(hive, &key, Some(&mut buf), &mut size) != ERROR_SUCCESS {
        return None;
    }
    Some(String::from_utf16_lossy(until_nul(&buf)))
}

fn read_default(
    hive: HKEY,
    key: &[u16],
    buf: Option<&mut [u16]>,
    size: &mut u32,
) -> windows::Win32::Foundation::WIN32_ERROR {
    // SAFETY: `key` is NUL-terminated; `buf`, when given, holds `size` bytes.
    unsafe {
        RegGetValueW(
            hive,
            PCWSTR(key.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            buf.map(|b| b.as_mut_ptr().cast()),
            Some(size),
        )
    }
}

/// .NET `File.Exists`: a file, not a folder; any failure is "no".
fn is_file(path: &str) -> bool {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: NUL-terminated path.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    attrs != INVALID_FILE_ATTRIBUTES && attrs & FILE_ATTRIBUTE_DIRECTORY.0 == 0
}

/// What `CreateProcessW` is given: .NET's `Process.Start` command line (the trimmed file name,
/// quoted unless it already is, then the arguments verbatim) and the folder's display path.
/// Arguments are never split or requoted: `{path}` substitution already placed the quotes.
pub struct LaunchLine {
    pub command_line: Vec<u16>,
    pub directory: WStr,
}

impl LaunchLine {
    pub fn new(exe: &str, args: &[u16], cwd: &Location) -> LaunchLine {
        let exe = exe.trim();
        let quoted = exe.len() >= 2 && exe.starts_with('"') && exe.ends_with('"');
        let mut line: Vec<u16> = Vec::new();
        if !quoted {
            line.push(u16::from(b'"'));
        }
        line.extend(exe.encode_utf16());
        if !quoted {
            line.push(u16::from(b'"'));
        }
        if !args.is_empty() {
            line.push(u16::from(b' '));
            line.extend_from_slice(args);
        }
        LaunchLine {
            command_line: line,
            directory: cwd.display(),
        }
    }
}

/// A failure's Win32 code as this port reports it. `None` would mean success here, so a code
/// nothing classifies (0 and 1223 included) is `Unknown`.
pub fn launch_outcome(code: u32) -> LaunchOutcome {
    LaunchOutcome::Failed(classify(code).unwrap_or(ErrorKind::Unknown))
}

/// Starts `exe` in `cwd` and lets go of it: no wait, handles closed at once. Never fails
/// toward the caller; only a cancel stops it. A blank executable (a custom terminal not yet
/// filled in) is `NotFound` without trying.
pub fn launch(
    exe: &str,
    args: &[u16],
    cwd: &Location,
    cancel: &Cancel,
) -> Result<LaunchOutcome, Halt> {
    cancel.check()?;
    if exe.trim().is_empty() {
        return Ok(LaunchOutcome::Failed(ErrorKind::NotFound));
    }
    let mut line = LaunchLine::new(exe, args, cwd);
    line.command_line.push(0);
    let directory = os_path(cwd);
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the command line is a mutable NUL-terminated buffer CreateProcessW may write;
    // the directory is NUL-terminated; both structs are valid locals.
    let r = unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.command_line.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR(directory.as_ptr()),
            &startup,
            &mut started,
        )
    };
    Ok(match r {
        Ok(()) => {
            // SAFETY: both handles came from the successful call and are closed once.
            unsafe {
                let _ = CloseHandle(started.hThread);
                let _ = CloseHandle(started.hProcess);
            }
            LaunchOutcome::Ok
        }
        Err(e) => launch_outcome(code_of(&e)),
    })
}
