//! What the screen holds back because the core has no rule for it yet. Each item names the
//! core area it waits for; when that area lands, its item here goes.
use flexdir_core::command::Command;

/// Whether the core handles `cmd`. Tabs, panes and splits, the tree and favorites, settings,
/// the window and tray commands and the known-folder rows still end in `todo!()`, so a key,
/// button or menu row for one of them is taken and dropped.
pub(crate) fn core_runs(cmd: Command) -> bool {
    match cmd {
        Command::GoBack
        | Command::GoForward
        | Command::GoUp
        | Command::Refresh
        | Command::EditAddress
        | Command::EndAddressEdit
        | Command::MoveFocus(..)
        | Command::ToggleFocused
        | Command::OpenFocused
        | Command::SelectAll
        | Command::Copy
        | Command::Cut
        | Command::Paste
        | Command::Delete
        | Command::BeginRename
        | Command::CancelRename
        | Command::NewFolder
        | Command::SortBy(_)
        | Command::ViewAs(_)
        | Command::GroupBy(_)
        | Command::CopyToOther
        | Command::MoveToOther
        | Command::Swallow => true,
        Command::OpenKnownFolder(_)
        | Command::OpenInEditor
        | Command::OpenInTerminal
        | Command::NextPane
        | Command::OpenOther
        | Command::ActivateTab
        | Command::NewTab
        | Command::CloseTab
        | Command::CloseOtherTabs
        | Command::CloseTabsToRight
        | Command::NextTab
        | Command::PrevTab
        | Command::ReopenTab
        | Command::DuplicateTab
        | Command::TogglePin
        | Command::RenameTab
        | Command::CancelTitleEdit
        | Command::SendTab
        | Command::SetSplit(_)
        | Command::SplitOnce
        | Command::ClosePane
        | Command::ToggleTree
        | Command::PinCurrentFolder
        | Command::OpenSettings
        | Command::CollapseTree
        | Command::Minimize
        | Command::ToggleMaximize
        | Command::CloseWindow
        | Command::FavPin
        | Command::FavRename
        | Command::FavCancelRename
        | Command::FavUp
        | Command::FavDown
        | Command::FavUnpin
        | Command::CloseSettings
        | Command::CheckUpdate
        | Command::OpenStateFolder
        | Command::UseCurrentFolderAsStart
        | Command::TestTerminal
        | Command::InstallUpdate
        | Command::DismissUpdate
        | Command::DismissCrash
        | Command::OpenWindow
        | Command::ShowPanel(_)
        | Command::Quit => false,
    }
}

/// The dark theme as the screen shows it. The core's projection applies the theme setting to
/// an OS theme it has no way to be told yet (`Job::SystemTheme`'s reply and
/// `Life::SystemThemeChanged` end in `todo!()`), and no settings file is read, so the
/// setting is always "follow the system": the OS theme decides.
pub(crate) fn dark(projected: bool, os_dark: bool) -> bool {
    projected || os_dark
}

/// The app's own rows of the shell context menu. Its one row pins a favorite, which the core
/// cannot do yet, so the menu is shown without it.
#[cfg(windows)]
pub(crate) fn shell_menu_rows(_asked: Vec<String>) -> Vec<String> {
    Vec::new()
}
