//! External tool buttons (VS Code, terminal): detection and launch. Spec 03 §22.
use crate::command::{self, Command};
use crate::effect::{Job, LaunchOutcome, Owner, Reply, Slot};
use crate::error::{self, ErrorKind};
use crate::msg::Target;
use crate::settings::{format_args, preset, terminal_command, TerminalChoice, TerminalPreset};
use crate::state::{App, FollowUp, Pane, Tab, TabId, Workspace};
use crate::update::{io, Out};

/// What the failure line calls the editor.
const EDITOR_NAME: &str = "VS Code";

/// What a failure line calls the terminal: the preset's label.
pub fn terminal_name(choice: &TerminalChoice) -> &'static str {
    match choice {
        TerminalChoice::Preset(p) => preset(*p).label,
        TerminalChoice::Custom { .. } => preset(TerminalPreset::Custom).label,
    }
}

/// Spec 03 §22.3. The button's condition is checked again here; the folder is always the
/// tab's current one, never the selection. Success says nothing.
pub fn command(app: &mut App, cmd: Command, target: Target, out: &mut Out) {
    let (Some(tab), Some(pane)) = (app.tab(target), app.pane_of(target)) else {
        return;
    };
    let Some(folder) = tab.nav.folder.clone().filter(|f| f.caps().can_run_tools) else {
        return;
    };
    let display = folder.display().to_display();
    let found = &tab.chrome.tools;
    let (exe, args, tool) = match cmd {
        // Quoted once: a second pair of quotes opens an empty window.
        Command::OpenInEditor => (found.editor.clone(), format!("\"{display}\""), EDITOR_NAME),
        _ => {
            let Some(pane) = app.ws.panes.iter().find(|p| p.id == pane) else {
                return;
            };
            let (_, template) = terminal_command(&pane.terminal);
            let args = format_args(Some(template), &folder).to_display();
            (found.terminal.clone(), args, terminal_name(&pane.terminal))
        }
    };
    let Some(exe) = exe else {
        return;
    };
    let id = tab.id;
    let busy = Some((command::scope(app, cmd, target), cmd));
    let then = FollowUp::Launched {
        tab: id,
        tool: tool.to_string(),
    };
    let job = Job::Launch {
        exe,
        args,
        cwd: folder,
    };
    // Not the tools slot: that one replaces, and a launch must not cancel a detection.
    io::ask(app, Owner::Tab(id), Slot::FileOp, busy, then, job, out);
}

/// A failed start goes to the tab's status line and leaves its status alone.
pub fn on_launched(app: &mut App, tab: TabId, tool: &str, body: Reply) {
    let failed = match body {
        Reply::Launched(LaunchOutcome::Ok) => return,
        Reply::Launched(LaunchOutcome::Failed(kind)) => kind,
        _ => ErrorKind::Unknown,
    };
    if let Some(tab) = app.tab_mut(Target::Tab(tab)) {
        tab.chrome.message = Some(error::tool_failure(failed, tool));
    }
}

/// Spec 03 §22.1: asks where VS Code and the pane's terminal are. The later ask wins: the
/// earlier one is cancelled and its answer, should it still come, is stale.
pub(crate) fn detect(tab: &mut Tab, terminal: &TerminalChoice, out: &mut Out) {
    let tools = &mut tab.chrome.tools;
    out.cancel(tab.id, Slot::Tools, tools.detect_gen);
    tools.detect_gen += 1;
    tools.detected_once = true;
    let job = Job::DetectTools {
        terminal: terminal.clone(),
    };
    out.io(tab.id, Slot::Tools, tools.detect_gen, job);
}

/// A detection that failed found neither.
pub fn on_reply(tab: &mut Tab, body: Reply) {
    let tools = &mut tab.chrome.tools;
    (tools.editor, tools.terminal) = match body {
        Reply::Tools { editor, terminal } => (editor, terminal),
        _ => (None, None),
    };
}

/// The pane's terminal choice. Its tabs look again when the choice really changed; a tab
/// that never looked does so even for an equal value, or a new tab given the default would
/// never look at all.
pub(crate) fn set_terminal(pane: &mut Pane, choice: &TerminalChoice, out: &mut Out) {
    let changed = pane.terminal != *choice;
    pane.terminal = choice.clone();
    for tab in &mut pane.tabs {
        if changed || !tab.chrome.tools.detected_once {
            detect(tab, choice, out);
        }
    }
}

/// Spec 04 §5: every tab of every pane, folded ones and background tabs included, looks
/// again. A tool may have been installed or removed while the window was hidden.
pub(crate) fn detect_all(ws: &mut Workspace, out: &mut Out) {
    for pane in &mut ws.panes {
        let terminal = pane.terminal.clone();
        for tab in &mut pane.tabs {
            detect(tab, &terminal, out);
        }
    }
}
