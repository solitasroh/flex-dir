//! Panes: split, MRU, other-pane commands, column widths, splitters. Spec 03 §24, 04 §1-§2.
use crate::command::Command;
use crate::msg::Target;
use crate::state::{App, PaneId, Workspace};
use crate::update::{Env, Out};

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §1-§2")
}

/// Spec 04 §2.1, §2.3: a visible pane becomes active and moves to the end of the MRU list. A
/// folded or unknown pane, or the active one, changes nothing. No selection is touched.
pub(crate) fn activate(ws: &mut Workspace, pane: PaneId) {
    if ws.active == pane || !ws.visible_panes().iter().any(|p| p.id == pane) {
        return;
    }
    ws.active = pane;
    ws.mru.retain(|&id| id != pane);
    ws.mru.push(pane);
}
