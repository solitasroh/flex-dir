//! Settings panel, theme, terminal test, update notice. Spec 04 §9-§11.
use crate::command::{self, Command};
use crate::effect::{Job, LaunchOutcome, Owner, Reply, Slot, StoreRead};
use crate::error::{self, ErrorKind};
use crate::location::Location;
use crate::msg::Target;
use crate::persist::json::Value;
use crate::settings::{
    self, format_args, terminal_choice, terminal_command, Reaction, Settings, StartMode,
    TerminalChoice,
};
use crate::state::{App, FollowUp, Scope, UpdateNotice};
use crate::update::{io, nav, tools, tree, Env, Out};

/// U+2026, one character.
pub const CHECKING: &str = "확인 중\u{2026}";
pub const UP_TO_DATE: &str = "최신 버전입니다.";
pub const CHECK_FAILED: &str = "확인하지 못했습니다. 잠시 뒤 다시 눌러 보세요.";

pub fn downloaded_text(version: &str) -> String {
    format!("새 버전 {version} 을 받았습니다 \u{2014} 알림에서 '지금 설치' 를 누르세요.")
}

/// The update bar's line (spec 04 §11.4).
pub fn update_bar_text(version: &str) -> String {
    format!("새 버전 {version} 이 준비됐습니다.")
}

pub fn opened_text(tool: &str) -> String {
    format!("{tool} 을(를) 열었습니다")
}

pub fn command(app: &mut App, cmd: Command, target: Target, env: &Env, out: &mut Out) {
    let busy = Some((command::scope(app, cmd, target), cmd));
    match cmd {
        // The last check's result is not kept for the next visit.
        Command::OpenSettings => {
            let s = &mut app.settings;
            s.open = true;
            s.update_status.clear();
            s.version = env.version.to_string();
            let shown = |l: &Location| l.display().to_display();
            s.state_folder_text = env.state_folder.as_ref().map(shown).unwrap_or_default();
        }
        Command::CloseSettings => app.settings.open = false,
        Command::CheckUpdate => {
            app.settings.update_status = CHECKING.to_string();
            check_update(app, true, busy, out);
        }
        Command::OpenStateFolder => {
            if let Some(folder) = env.state_folder.clone() {
                app.settings.open = false;
                open_in_active_tab(app, folder, out);
            }
        }
        Command::UseCurrentFolderAsStart => use_current_folder(app, out),
        Command::TestTerminal => test_terminal(app, busy, env, out),
        Command::InstallUpdate => {
            if let UpdateNotice::Ready { version } = &app.update {
                io::tell(Job::UpdateApply(version.clone()), out);
            }
        }
        // Only the bar goes: what was downloaded is applied by the next start.
        Command::DismissUpdate => app.update = UpdateNotice::None,
        _ => {}
    }
}

fn open_in_active_tab(app: &mut App, folder: Location, out: &mut Out) {
    let active = app.ws.active;
    if let Some(pane) = app.ws.panes.iter_mut().find(|p| p.id == active) {
        nav::navigate(pane.active_tab_mut(), folder, out);
    }
}

// ---- values (spec 04 §9.2) ----

/// What the file holds, put on screen without saving it back or telling anyone: the
/// restore pushes policy and terminal to the panes itself.
pub(crate) fn load(app: &mut App, read: StoreRead<Settings>) {
    let value = match read {
        StoreRead::Ok(value) => value,
        StoreRead::Corrupt | StoreRead::Unreadable => Settings::default(),
    };
    let s = &mut app.settings;
    let shown = |l: &Location| l.display().to_display();
    s.start_folder_text = value.start_folder.as_ref().map(shown).unwrap_or_default();
    s.start_folder_error = None;
    s.terminal_exe_text = value.terminal_exe.clone().unwrap_or_default();
    s.terminal_args_text = value.terminal_args.clone().unwrap_or_default();
    s.value = value;
}

/// The whole settings are written at every change, unwaited; a failed write leaves the
/// screen as chosen. A value put in again is no change: nothing is written or told.
fn changed(app: &mut App, before: &Settings, out: &mut Out) {
    if app.settings.value == *before {
        return;
    }
    io::tell(Job::SaveSettings(app.settings.value.clone()), out);
    let mut reactions: Vec<Reaction> = Vec::new();
    for spec in settings::SETTINGS {
        let moved = (spec.encode)(before) != (spec.encode)(&app.settings.value);
        if moved && !reactions.contains(&spec.reaction) {
            reactions.push(spec.reaction);
        }
    }
    for reaction in reactions {
        react(app, reaction, out);
    }
}

/// What a changed setting does to the running workspace. One reaction per kind however many
/// of its fields moved at once.
fn react(app: &mut App, reaction: Reaction, out: &mut Out) {
    match reaction {
        Reaction::None | Reaction::Theme => {}
        Reaction::HiddenPolicy => {
            let show = app.settings.value.show_hidden;
            nav::show_hidden_changed(&mut app.ws, show, out);
            tree::hidden_changed(app, show, out);
        }
        Reaction::Terminal => push_terminal(app, out),
    }
}

/// Every pane, folded ones included, gets the terminal choice; tabs look for it again when
/// it changed for them (spec 04 §9.4).
pub(crate) fn push_terminal(app: &mut App, out: &mut Out) {
    let choice = terminal_choice(&app.settings.value);
    for pane in &mut app.ws.panes {
        tools::set_terminal(pane, &choice, out);
    }
}

/// A radio button or a list row was picked: the value is its row's JSON name, decoded as
/// the file's would be.
pub fn pick(app: &mut App, key: &str, value: &str, out: &mut Out) {
    put(
        app,
        key,
        &Value::String(value.encode_utf16().collect()),
        out,
    );
}

pub fn check(app: &mut App, key: &str, checked: bool, out: &mut Out) {
    put(app, key, &Value::Bool(checked), out);
}

fn put(app: &mut App, key: &str, value: &Value, out: &mut Out) {
    let Some(spec) = settings::setting(key) else {
        return;
    };
    let before = app.settings.value.clone();
    if (spec.decode)(value, &mut app.settings.value).is_ok() {
        changed(app, &before, out);
    }
}

/// A text box lost focus. The text stays as typed; what it means goes to the settings.
pub fn text(app: &mut App, key: &str, text: String, out: &mut Out) {
    let s = &mut app.settings;
    match key {
        "startFolder" => {
            if s.start_folder_text == text {
                return;
            }
            let (folder, error) = start_folder_of(&text);
            s.start_folder_text = text;
            s.start_folder_error = error;
            s.value.start_folder = folder;
            // Saved whatever it parsed to: the box's meaning is what the file must hold.
            return io::tell(Job::SaveSettings(s.value.clone()), out);
        }
        "terminalExecutable" => s.terminal_exe_text = text.clone(),
        "terminalArguments" => s.terminal_args_text = text.clone(),
        _ => return,
    }
    put(app, key, &Value::String(text.encode_utf16().collect()), out);
}

/// Spec 04 §9.3: blank is "no folder" without an error; a path that does not parse is "no
/// folder" too, with the reason alone (the path is in the box already).
pub fn start_folder_of(text: &str) -> (Option<Location>, Option<String>) {
    if text.trim().is_empty() {
        return (None, None);
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    match Location::parse(&units) {
        Ok(folder) => (Some(folder), None),
        Err(e) => (None, Some(error::parse_error(e, ""))),
    }
}

/// `현재 폴더로`: the active tab's current folder goes into the box and the mode becomes
/// "fixed". Nothing for a tab that shows no folder.
fn use_current_folder(app: &mut App, out: &mut Out) {
    let Some(folder) = app.ws.active_pane().active_tab().nav.folder.clone() else {
        return;
    };
    let before = app.settings.value.clone();
    let s = &mut app.settings;
    s.start_folder_text = folder.display().to_display();
    s.start_folder_error = None;
    s.value.start_folder = Some(folder);
    s.value.start_mode = StartMode::Fixed;
    changed(app, &before, out);
}

// ---- theme (spec 04 §10) ----

/// What the OS said about dark mode. Unreadable at the start is light; unreadable later
/// changes nothing.
pub(crate) fn on_system_theme(app: &mut App, body: Reply) {
    if let Reply::Bool(dark) = body {
        app.settings.os_dark = dark;
    }
}

// ---- terminal test (spec 04 §9.5) ----

/// `실행해 보기`: the chosen terminal opens in the state folder. The old result goes first.
/// A custom terminal is taken as typed; a preset is looked for.
fn test_terminal(app: &mut App, busy: Option<(Scope, Command)>, env: &Env, out: &mut Out) {
    let Some(folder) = env.state_folder.clone() else {
        return;
    };
    app.settings.terminal_test = None;
    let choice = terminal_choice(&app.settings.value);
    let label = tools::terminal_name(&choice).to_string();
    let (_, template) = terminal_command(&choice);
    let args = format_args(Some(template), &folder).to_display();
    match &choice {
        TerminalChoice::Custom { exe, .. } => {
            let exe = exe.clone();
            start_terminal(app, exe, label, args, busy, env, out);
        }
        TerminalChoice::Preset(_) => {
            let then = FollowUp::TerminalFound { label, args };
            let job = Job::DetectTools { terminal: choice };
            io::ask(app, Owner::Workspace, Slot::Tools, busy, then, job, out);
        }
    }
}

pub fn on_terminal_found(
    app: &mut App,
    label: String,
    args: String,
    body: Reply,
    busy: Option<(Scope, Command)>,
    env: &Env,
    out: &mut Out,
) {
    let exe = match body {
        Reply::Tools { terminal, .. } => terminal,
        _ => None,
    };
    start_terminal(app, exe, label, args, busy, env, out);
}

fn start_terminal(
    app: &mut App,
    exe: Option<String>,
    label: String,
    args: String,
    busy: Option<(Scope, Command)>,
    env: &Env,
    out: &mut Out,
) {
    let (Some(exe), Some(cwd)) = (exe, env.state_folder.clone()) else {
        app.settings.terminal_test = Some(error::tool_failure(ErrorKind::NotFound, &label));
        return;
    };
    let then = FollowUp::TerminalTried { label };
    let job = Job::Launch { exe, args, cwd };
    io::ask(app, Owner::Workspace, Slot::FileOp, busy, then, job, out);
}

/// Unlike the toolbar button, the test says so when it worked.
pub fn on_terminal_tried(app: &mut App, label: &str, body: Reply) {
    app.settings.terminal_test = Some(match body {
        Reply::Launched(LaunchOutcome::Ok) => opened_text(label),
        Reply::Launched(LaunchOutcome::Failed(kind)) => error::tool_failure(kind, label),
        _ => error::tool_failure(ErrorKind::Unknown, label),
    });
}

// ---- update notice (spec 04 §11) ----

/// One check: the feed is asked; a newer version is downloaded before anything is shown.
/// The check at the start says nothing however it ends; the one from the panel says how it
/// went.
pub(crate) fn check_update(
    app: &mut App,
    manual: bool,
    busy: Option<(Scope, Command)>,
    out: &mut Out,
) {
    let then = FollowUp::UpdateChecked { manual };
    io::ask(
        app,
        Owner::Workspace,
        Slot::Update,
        busy,
        then,
        Job::UpdateCheck,
        out,
    );
}

fn say(app: &mut App, manual: bool, text: String) {
    if manual {
        app.settings.update_status = text;
    }
}

pub fn on_update_checked(
    app: &mut App,
    manual: bool,
    body: Reply,
    busy: Option<(Scope, Command)>,
    out: &mut Out,
) {
    match body {
        Reply::Text(Some(version)) => {
            let job = Job::UpdateDownload(version.clone());
            let then = FollowUp::UpdateDownloaded { version, manual };
            io::ask(app, Owner::Workspace, Slot::Update, busy, then, job, out);
        }
        Reply::Text(None) => say(app, manual, UP_TO_DATE.to_string()),
        _ => say(app, manual, CHECK_FAILED.to_string()),
    }
}

pub fn on_update_downloaded(app: &mut App, version: String, manual: bool, body: Reply) {
    match body {
        Reply::End(Ok(())) => {
            say(app, manual, downloaded_text(&version));
            app.update = UpdateNotice::Ready { version };
        }
        _ => say(app, manual, CHECK_FAILED.to_string()),
    }
}
