//! Behaviors the spec marks as uncertain and `design/behavior-decisions.md` lists under B.
//!
//! One named function per item. Its body is the current C# behavior and its doc comment names
//! the spec item. Rule code calls the function and never inlines the decision, so flipping one
//! item is a one-line change here plus its test.

/// B-9 (spec 05 uncertain 4): a tab-strip wheel delta in whole 120-unit notches, by truncating
/// integer division. Precision touchpads send deltas under 120 and so never move the strip.
pub fn tab_strip_wheel_notches(delta: i32) -> i32 {
    delta / 120
}

/// Spec 03 uncertain 1: whether a same-folder reread (F5, overflow reread, tab activation)
/// resets the watch overflow count and the "auto refresh slowed" flag. Only leaving the folder
/// does: the reread is the cure for an overflow, so resetting on it would hold the count at 0.
pub fn reread_resets_watch_backoff() -> bool {
    false
}

/// B-4 (spec 03 uncertain 2): whether a failed open blanks the free-space text. It stays, so
/// the previous folder's drive shows beside the failure reason.
pub fn failed_open_clears_free_space() -> bool {
    false
}

/// Spec 03 uncertain 3: whether a rejected address puts the tab in the error status. It does,
/// though list and watch live on, so the reason stays in the status bar until the next open.
pub fn rejected_address_is_error_status() -> bool {
    true
}

/// Spec 03 uncertain 8: whether a watch update takes the selection computed from the snapshot
/// it started with, overwriting what the user selected while it ran.
pub fn watch_update_overwrites_selection() -> bool {
    true
}

/// Spec 03 uncertain 9: whether leaving the folder ends an inline rename. It does not, so the
/// editor can attach to a same-named item in the new folder.
pub fn leaving_folder_ends_rename() -> bool {
    false
}

/// Spec 03 uncertain 12: whether a failed single-entry read ends the watch. It does, silently;
/// external changes are missed until the next open or refresh.
pub fn failed_reread_ends_watch() -> bool {
    true
}

/// Spec 03 uncertain 14: whether restoring a folder's view with another group key re-sorts the
/// list still on screen before the new folder's first batch replaces it.
pub fn restored_group_resorts_shown_list() -> bool {
    true
}

/// Spec 03 uncertain 19: whether a same-folder reread closes the address box and overwrites
/// what was being typed with the folder's path.
pub fn reread_closes_address_edit() -> bool {
    true
}

/// B-1 (spec 05 uncertain 2): whether a name editor lets the keys it does not swallow through
/// to the pane and window. It does: `Ctrl+L`/`Alt+D` open the address box (the editor loses
/// focus, so the rename is cancelled) and `Ctrl+W`, `F6`, `Alt+←` act as anywhere else.
pub fn name_editor_lets_shortcuts_through() -> bool {
    true
}

/// B-5 (spec 03 uncertain 4): whether only arrow moves skip the items of collapsed groups.
/// They do; type-ahead, Shift+click ranges, Ctrl+Space, Enter and Ctrl+A see the whole list,
/// so type-ahead can put focus and selection on a row that is not drawn.
pub fn only_arrow_moves_skip_collapsed_groups() -> bool {
    true
}

/// B-6 (spec 03 uncertain 13): whether a cut pasted into the folder it came from still goes to
/// the shell. It does; moving to another pane and dropping filter that case, paste does not.
pub fn paste_of_cut_into_its_own_folder_runs() -> bool {
    true
}

/// B-11 (spec 05 uncertain 6): whether Esc in the address box puts the current path back. It
/// does not: the box writes every keystroke through, so the typed text stays and the next
/// `Ctrl+L` shows it again.
pub fn address_escape_restores_path() -> bool {
    false
}
