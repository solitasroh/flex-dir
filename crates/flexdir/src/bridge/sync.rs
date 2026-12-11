//! Projection -> Slint. Only what differs from the projection already on screen is set, and
//! an item area's model holds the visible window alone (tens of rows for any folder size).
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use flexdir_core::command::{self, BarItem, Command, MenuId, TOOLBAR};
use flexdir_core::git::RowMark;
use flexdir_core::layout::{TOOL_BUTTON_WIDTH, TOOL_SEPARATOR_WIDTH};
use flexdir_core::msg::{Input, Msg};
use flexdir_core::policy;
use flexdir_core::state::SidePanel;
use flexdir_core::update::settings::update_bar_text;
use flexdir_core::view::{
    AppView, ButtonAction, ButtonView, CellKind, CellView, ItemAreaView, PaneView, ToolItemView,
    TreeRowView,
};
use flexdir_core::viewmode;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::images::Images;
use super::{icons, panel, put, Bridge, Place, PLACES};
use crate::ui;

/// Mockup d1 draws the toolbar's leading run, the items that never fold, in the navigation
/// row: this many of the projected items.
fn nav_row_items() -> usize {
    let leading = TOOLBAR
        .iter()
        .take_while(|e| e.fold_rank == 0 && !e.align_right);
    leading.count()
}

/// What the core's fold counts for the items the navigation row carries: the leading run and
/// the known-folder menu. The tab row's own width is for the rest.
pub(super) fn nav_row_width() -> f32 {
    let leading = TOOLBAR.iter().take(nav_row_items()).map(|e| match e.item {
        BarItem::Separator => TOOL_SEPARATOR_WIDTH,
        _ => TOOL_BUTTON_WIDTH,
    });
    leading.sum::<f32>() + TOOL_BUTTON_WIDTH
}

fn in_nav_row(index: usize, item: &ToolItemView) -> bool {
    let known_folders = matches!(
        item,
        ToolItemView::Button { button, .. }
            if button.action == ButtonAction::Open(MenuId::KnownFolders)
    );
    index < nav_row_items() || known_folders
}

fn tool(index: usize, item: &ToolItemView) -> ui::ToolItem {
    match item {
        ToolItemView::Separator => icons::separator(index),
        ToolItemView::Button { button, .. } => icons::button(index, button),
    }
}

/// The button of a bar that runs `cmd`.
fn button_for(bar: &[ButtonView], cmd: Command) -> Option<&ButtonView> {
    bar.iter().find(|b| b.action == ButtonAction::Run(cmd))
}

/// Tooltips and names of the window's own buttons, from the projection's bars and the
/// command table.
fn chrome(view: &AppView) -> ui::Chrome {
    let tip = |bar: &[ButtonView], cmd| -> slint::SharedString {
        button_for(bar, cmd).map_or_else(Default::default, |b| b.tooltip.as_str().into())
    };
    let label = |cmd| -> slint::SharedString { command::spec(cmd).label.into() };
    let pin = button_for(&view.title_bar, Command::PinCurrentFolder);
    ui::Chrome {
        pin_tip: tip(&view.title_bar, Command::PinCurrentFolder),
        pin_enabled: pin.is_some_and(|b| b.enabled),
        tree_tip: tip(&view.title_bar, Command::ToggleTree),
        favorites_tip: tip(&view.activity, Command::ShowPanel(SidePanel::Favorites)),
        settings_tip: tip(&view.title_bar, Command::OpenSettings),
        split_name: command::menu_button(MenuId::Split).1.into(),
        collapse_text: label(Command::CollapseTree),
        collapse_tip: command::tooltip(Command::CollapseTree).into(),
        close_tab_tip: command::tooltip(Command::CloseTab).into(),
        close_tab_name: label(Command::CloseTab),
        new_tab_tip: command::tooltip(Command::NewTab).into(),
        new_tab_name: label(Command::NewTab),
        install_text: label(Command::InstallUpdate),
        later_text: label(Command::DismissUpdate),
        dismiss_text: label(Command::DismissCrash),
        settings_title: label(Command::OpenSettings),
        settings_close_name: label(Command::CloseSettings),
    }
}

/// The update notice's line in three parts, so the version can be drawn bold. The parts
/// around the version are read off the core's own sentence.
fn update_notice(line: Option<&str>) -> ui::UpdateNotice {
    const MARK: &str = "\u{0}";
    let Some(line) = line else {
        return ui::UpdateNotice::default();
    };
    let template = update_bar_text(MARK);
    let (before, after) = template.split_once(MARK).unwrap_or((&template, ""));
    let version = line
        .strip_prefix(before)
        .and_then(|rest| rest.strip_suffix(after));
    match version {
        Some(version) => ui::UpdateNotice {
            shown: true,
            before: before.into(),
            version: version.into(),
            after: after.into(),
        },
        None => ui::UpdateNotice {
            shown: true,
            before: line.into(),
            ..Default::default()
        },
    }
}

/// How `side-panel.slint` numbers the kind icons, by the glyph the core names a kind with.
fn tree_icon(glyph: char) -> i32 {
    match glyph {
        '\u{E756}' => 5,
        '\u{E7F4}' => 4,
        '\u{E735}' => 3,
        '\u{E968}' => 2,
        '\u{E704}' => 1,
        _ => 0,
    }
}

fn tree_rows(rows: &[TreeRowView]) -> Vec<ui::TreeRow> {
    // Rows come depth first, so a row's parent is the nearest one above it that is less deep.
    let parent = |at: usize| {
        let above = rows[..at].iter().rposition(|r| r.depth < rows[at].depth);
        above.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1)
    };
    let row = |(at, r): (usize, &TreeRowView)| ui::TreeRow {
        depth: i32::from(r.depth),
        parent: parent(at),
        label: r.label.as_str().into(),
        icon: tree_icon(r.glyph),
        accent: r.accent,
        bold: r.bold,
        expandable: r.expandable,
        expanded: r.expanded,
        selected: r.selected,
        editing: r.editing.is_some(),
        edit_text: r.editing.as_deref().unwrap_or_default().into(),
    };
    rows.iter().enumerate().map(row).collect()
}

fn selected(rows: &[TreeRowView]) -> i32 {
    let at = rows.iter().position(|r| r.selected);
    at.map_or(-1, |i| i32::try_from(i).unwrap_or(-1))
}

/// Which name editor the projection has open: a tab's title, a favorite's label.
fn editors(view: &AppView) -> (bool, bool) {
    let title = view.panes.iter().flat_map(|p| &p.tabs).any(|t| t.editing);
    let rows = match view.side {
        Some(SidePanel::Tree) => &view.tree.rows[..],
        Some(SidePanel::Favorites) => &view.favorites[..],
        None => &[],
    };
    (title, rows.iter().any(|r| r.editing.is_some()))
}

impl Bridge {
    pub fn sync(&self, view: &AppView) {
        let mut tell = Vec::new();
        let (was_editing, lost_editor) = {
            let mut shown = self.shown.borrow_mut();
            let old = shown.as_ref();
            self.show_window(old, view);
            self.show_side(old, view);
            let mut lost_editor = None;
            for (place, slot) in self.places.iter().enumerate() {
                let (before, pane) = (old.and_then(|o| o.panes.get(place)), view.panes.get(place));
                if before != pane {
                    self.fill_models(slot, before, pane);
                }
                let Some(pane) = pane else {
                    continue;
                };
                self.follow_scroll(place, slot, &pane.area);
                let drawn = pane.area.cells.iter().any(|c| c.renaming);
                if pane.area.rename.is_some() && !drawn {
                    lost_editor = Some(pane.area.tab);
                }
            }
            let was_editing = old.map_or((false, false), editors);
            *shown = Some(view.clone());
            (was_editing, lost_editor)
        };
        for place in 0..PLACES {
            self.show_scalars(place);
            tell.extend(self.changed_widths(place));
        }
        self.return_focus(was_editing, editors(view));
        // The cell under the editor scrolled out of the drawn window and took the text box
        // with it: that is the editor losing focus.
        if let Some(tab) = lost_editor {
            tell.push(Msg::Input(Input::RenameFocusLost { tab }));
        }
        for msg in tell {
            self.send(msg);
        }
    }

    /// The window's own parts: theme, split, title bar, notices, status bar, settings.
    fn show_window(&self, old: Option<&AppView>, view: &AppView) {
        let ui = &self.ui;
        if old.map(|o| o.dark) != Some(view.dark) {
            ui.global::<ui::Theme>().set_dark(view.dark);
        }
        if old.map(|o| o.split) != Some(view.split) {
            ui.set_split(i32::from(view.split));
        }
        if old.is_none() {
            let labels = (1..=4u8).map(|n| command::spec(Command::SetSplit(n)).label.into());
            let labels: Vec<slint::SharedString> = labels.collect();
            ui.set_split_labels(ModelRc::from(Rc::new(VecModel::from(labels))));
        }
        if old.map(|o| (o.col_ratio, o.row_ratio)) != Some((view.col_ratio, view.row_ratio)) {
            ui.set_col_ratio(view.col_ratio);
            ui.set_row_ratio(view.row_ratio);
        }
        if old.map(|o| o.maximized) != Some(view.maximized) {
            ui.set_window_maximized(view.maximized);
        }
        let active = |v: &AppView| v.panes.iter().position(|p| p.active);
        if old.map(active) != Some(active(view)) {
            ui.set_active_pane(active(view).map_or(0, |i| i as i32));
        }
        if old.map(|o| (&o.title_bar, &o.activity)) != Some((&view.title_bar, &view.activity)) {
            ui.set_chrome(chrome(view));
        }
        if old.map(|o| &o.update_bar) != Some(&view.update_bar) {
            ui.set_update(update_notice(view.update_bar.as_deref()));
        }
        if old.map(|o| &o.crash_bar) != Some(&view.crash_bar) {
            ui.set_crash_text(view.crash_bar.as_deref().unwrap_or_default().into());
        }
        if old.map(|o| &o.settings) != Some(&view.settings) {
            let rows = view.settings.as_ref().map(|s| &s.rows[..]);
            put(&self.settings, panel::lines(rows.unwrap_or_default()));
            ui.set_settings_open(view.settings.is_some());
        }
        let (title, label) = editors(view);
        if old.map(editors) != Some((title, label)) {
            ui.set_title_editing(title);
            ui.set_label_editing(label);
        }
    }

    fn show_side(&self, old: Option<&AppView>, view: &AppView) {
        let ui = &self.ui;
        if old.map(|o| o.side) != Some(view.side) {
            ui.set_side(match view.side {
                None => 0,
                Some(SidePanel::Tree) => 1,
                Some(SidePanel::Favorites) => 2,
            });
        }
        let width = view.side_columns.0;
        if width > 0.0 && old.map(|o| o.side_columns.0) != Some(width) {
            ui.set_side_width(width);
        }
        let rows = (&view.tree.rows, &view.favorites);
        if old.map(|o| (&o.tree.rows, &o.favorites)) != Some(rows) {
            put(&self.tree, tree_rows(&view.tree.rows));
            ui.set_tree_selected(selected(&view.tree.rows));
            put(&self.favorites, tree_rows(&view.favorites));
            ui.set_favorite_selected(selected(&view.favorites));
        }
    }

    /// An editor that closed leaves the keyboard nowhere: the tree a favorite's label sat in
    /// takes it, unless focus already went somewhere on its own. Whether a tab's title
    /// editor gives it to the list is the core's decision.
    fn return_focus(&self, was: (bool, bool), now: (bool, bool)) {
        let ui = &self.ui;
        let free = || ui.get_focus_zone() == ui::FocusZone::Other;
        if was.0 && !now.0 && free() && policy::closed_tab_title_editor_focuses_list() {
            if let Some(place) = self.active_place() {
                ui.invoke_focus_list(place as i32);
            }
        }
        if was.1 && !now.1 && free() {
            ui.invoke_focus_tree();
        }
    }

    /// The models of a place: tabs, tools, breadcrumbs, cells.
    fn fill_models(&self, slot: &Place, old: Option<&PaneView>, pane: Option<&PaneView>) {
        let Some(pane) = pane else {
            slot.tabs.set_vec(Vec::new());
            slot.crumbs.set_vec(Vec::new());
            slot.tab_tools.set_vec(Vec::new());
            slot.nav_tools.set_vec(Vec::new());
            slot.rows.borrow_mut().show(&[], &self.images.borrow());
            return;
        };
        if old.map(|o| &o.tabs) != Some(&pane.tabs) {
            let chips = pane.tabs.iter().map(|t| ui::TabChip {
                title: t.title.as_str().into(),
                tooltip: t.tooltip.as_deref().unwrap_or_default().into(),
                active: t.active,
                pinned: t.pinned,
                closable: t.closable,
                editing: t.editing,
                x: t.x,
                width: t.width,
            });
            put(&slot.tabs, chips.collect());
        }
        if old.map(|o| &o.toolbar) != Some(&pane.toolbar) {
            let items = pane.toolbar.iter().enumerate();
            let (nav, tab): (Vec<_>, Vec<_>) = items.partition(|(i, item)| in_nav_row(*i, item));
            let model = |items: Vec<(usize, &ToolItemView)>| -> Vec<ui::ToolItem> {
                items.into_iter().map(|(i, item)| tool(i, item)).collect()
            };
            put(&slot.nav_tools, model(nav));
            put(&slot.tab_tools, model(tab));
        }
        if old.map(|o| &o.address.segments) != Some(&pane.address.segments) {
            let last = pane.address.segments.len().saturating_sub(1);
            let crumbs = pane.address.segments.iter().enumerate();
            let crumbs = crumbs.map(|(i, (label, _, _))| ui::Crumb {
                label: label.as_str().into(),
                last: i == last,
            });
            put(&slot.crumbs, crumbs.collect());
        }
        if old.map(|o| &o.area.cells) != Some(&pane.area.cells) {
            let images = self.images.borrow();
            slot.rows.borrow_mut().show(&pane.area.cells, &images);
        }
    }

    /// The core moved the list (focus follows, scroll keeping, another tab): the scroll view
    /// follows. Its own offsets are zero or negative.
    fn follow_scroll(&self, place: usize, slot: &Place, area: &ItemAreaView) {
        if area.offset != slot.reported.get() {
            slot.reported.set(area.offset);
            self.ui
                .invoke_scroll_to(place as i32, -area.offset.0, -area.offset.1);
        }
    }

    /// The widths a place has for its tools and its tabs, when the core has not been told
    /// them for the pane that is there now.
    pub(super) fn changed_widths(&self, place: usize) -> Vec<Msg> {
        let Some((pane, _)) = self.pane_at(place) else {
            return Vec::new();
        };
        let i = place as i32;
        let tools = self.ui.invoke_tools_width(i) + nav_row_width();
        let tabs = self.ui.invoke_tabs_width(i);
        let slot = &self.places[place];
        let told = slot.widths.get();
        slot.widths.set(Some((pane, tools, tabs)));
        let mut out = Vec::new();
        if told.map(|(p, w, _)| (p, w)) != Some((pane, tools)) {
            out.push(Msg::Input(Input::ToolbarWidth { pane, width: tools }));
        }
        if told.map(|(p, _, w)| (p, w)) != Some((pane, tabs)) {
            out.push(Msg::Input(Input::TabStripWidth { pane, width: tabs }));
        }
        out
    }

    /// The scalar part of a place, from the projection on screen, the focus requests and the
    /// tab drag in progress. Set only when it differs from what the screen holds.
    pub(super) fn show_scalars(&self, place: usize) {
        let slot = &self.places[place];
        let data = {
            let shown = self.shown.borrow();
            let pane = shown.as_ref().and_then(|v| v.panes.get(place));
            pane.map_or_else(ui::PaneData::default, |pane| self.pane_data(place, pane))
        };
        let changed = *slot.data.borrow() != data;
        if changed {
            *slot.data.borrow_mut() = data.clone();
            match place {
                0 => self.ui.set_pane0(data),
                1 => self.ui.set_pane1(data),
                2 => self.ui.set_pane2(data),
                _ => self.ui.set_pane3(data),
            }
        }
    }

    fn pane_data(&self, place: usize, pane: &PaneView) -> ui::PaneData {
        let slot = &self.places[place];
        let area = &pane.area;
        let editor = area
            .cells
            .iter()
            .find(|c| c.renaming)
            .zip(area.rename.as_ref());
        let rename = editor.map_or_else(ui::RenameBox::default, |(cell, rename)| ui::RenameBox {
            open: true,
            x: cell.rect.x,
            y: cell.rect.y,
            w: cell.rect.w,
            h: cell.rect.h,
            text: rename.text.as_str().into(),
            select_from: i32::try_from(rename.select.0).unwrap_or(0),
            select_to: i32::try_from(rename.select.1).unwrap_or(i32::MAX),
        });
        let marquee = area.marquee.map_or_else(ui::Frame::default, |r| ui::Frame {
            shown: true,
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        });
        let columns = pane
            .columns
            .map_or_else(ui::Columns::default, |c| ui::Columns {
                name: c[0],
                location: pane.location_column.unwrap_or(0.0),
                size: c[1],
                kind: c[2],
                modified: c[3],
            });
        let (sort_column, sort_descending) = pane.sort_indicator.unwrap_or((u8::MAX, false));
        let drag = self.tab_drag.borrow();
        let drag = drag.as_ref().filter(|d| d.dragging);
        let over = drag.and_then(|d| d.over).filter(|o| o.place == place);
        let line = over.and_then(|o| o.gap);
        let git = pane.status.git.as_ref();
        ui::PaneData {
            shown: true,
            active: pane.active,
            row: i32::from(pane.cell.row),
            row_span: i32::from(pane.cell.row_span),
            col: i32::from(pane.cell.col),
            col_span: i32::from(pane.cell.col_span),
            tabs: ModelRc::from(slot.tabs.clone()),
            tab_tools: ModelRc::from(slot.tab_tools.clone()),
            nav_tools: ModelRc::from(slot.nav_tools.clone()),
            crumbs: ModelRc::from(slot.crumbs.clone()),
            address_text: pane.address.text.as_str().into(),
            address_editing: pane.address.editing,
            address_focus_requests: slot.address_requests.get(),
            search_text: pane.search.text.as_str().into(),
            search_editing: pane.search.editing,
            search_regex: pane.search.regex,
            search_error: pane.search.error.as_deref().unwrap_or_default().into(),
            search_enabled: pane.search.enabled,
            search_focus_requests: slot.search_requests.get(),
            details: pane.columns.is_some(),
            columns,
            sort_column: i32::from(sort_column),
            sort_descending,
            cells: slot.rows.borrow().model(),
            template: viewmode::spec(area.mode).cell_template.into(),
            content_width: area.content_size.0,
            content_height: area.content_size.1,
            empty_text: pane.empty_text.unwrap_or_default().into(),
            marquee,
            rename,
            rename_focus_requests: slot.rename_requests.get(),
            dragged_tab: drag
                .filter(|d| d.from == place)
                .map_or(-1, |d| d.index as i32),
            drop_target: over.is_some_and(|o| o.gap.is_none()),
            insertion_shown: line.is_some(),
            insertion_x: line.map_or(0.0, |(_, x)| x),
            status_left: pane.status.left.as_str().into(),
            status_error: pane.status.error,
            status_free: pane.status.right.as_str().into(),
            status_view: pane.status.view_mode.into(),
            git_shown: pane.status.git.is_some(),
            git_branch: git.map(|g| g.branch.as_str()).unwrap_or_default().into(),
            git_arrows: git.map(|g| g.arrows.as_str()).unwrap_or_default().into(),
            git_changes: git.map(|g| g.changes.as_str()).unwrap_or_default().into(),
            git_tooltip: git.map(|g| g.tooltip.as_str()).unwrap_or_default().into(),
        }
    }
}

/// The item area's model. A row keeps its place in the model while its slot stays in the
/// visible window, so scrolling by a line rewrites the one row that came into view.
#[derive(Default)]
pub(super) struct Rows {
    model: Rc<VecModel<ui::Cell>>,
    shown: Vec<CellView>,
}

type Spot = (u32, u32);

fn spot(cell: &CellView) -> Spot {
    (cell.rect.x.to_bits(), cell.rect.y.to_bits())
}

impl Rows {
    pub(super) fn model(&self) -> ModelRc<ui::Cell> {
        ModelRc::from(self.model.clone())
    }

    fn show(&mut self, cells: &[CellView], images: &Images) {
        let wanted: HashMap<Spot, &CellView> = cells.iter().map(|c| (spot(c), c)).collect();
        let mut kept: HashSet<Spot> = HashSet::new();
        let mut free = Vec::new();
        for (i, row) in self.shown.iter_mut().enumerate() {
            match wanted.get(&spot(row)) {
                Some(&cell) => {
                    kept.insert(spot(cell));
                    if row != cell {
                        *row = cell.clone();
                        self.model.set_row_data(i, slint_cell(cell, images));
                    }
                }
                None => free.push(i),
            }
        }
        for cell in cells.iter().filter(|c| !kept.contains(&spot(c))) {
            match free.pop() {
                Some(i) => {
                    self.shown[i] = cell.clone();
                    self.model.set_row_data(i, slint_cell(cell, images));
                }
                None => {
                    self.shown.push(cell.clone());
                    self.model.push(slint_cell(cell, images));
                }
            }
        }
        // Highest first: removing a row shifts the ones after it.
        free.sort_unstable();
        for i in free.into_iter().rev() {
            self.shown.remove(i);
            self.model.remove(i);
        }
    }
}

fn slint_cell(cell: &CellView, images: &Images) -> ui::Cell {
    let (header, name, count, collapsed) = match &cell.kind {
        CellKind::Entry => (false, cell.name.as_str(), 0, false),
        CellKind::GroupHeader {
            label,
            count,
            collapsed,
        } => (
            true,
            label.as_str(),
            i32::try_from(*count).unwrap_or(i32::MAX),
            *collapsed,
        ),
    };
    let icon = cell.image.and_then(|key| images.named(key));
    ui::Cell {
        x: cell.rect.x,
        y: cell.rect.y,
        w: cell.rect.w,
        h: cell.rect.h,
        header,
        name: name.into(),
        location: cell.location.as_str().into(),
        tip: cell.tip.as_str().into(),
        size: cell.size.as_str().into(),
        kind: cell.type_name.as_str().into(),
        modified: cell.modified.as_str().into(),
        selected: cell.selected,
        focused: cell.focused,
        renaming: cell.renaming,
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        count,
        collapsed,
        git_mark: cell.git.map_or("", RowMark::letter).into(),
        git_tone: cell.git.map_or(0, git_tone),
    }
}

/// The tone `Cell.git-tone` paints a row's name and mark with (types.slint).
fn git_tone(mark: RowMark) -> i32 {
    match mark {
        RowMark::Inside | RowMark::Modified => 1,
        RowMark::Untracked | RowMark::Staged | RowMark::Added | RowMark::Renamed => 2,
        RowMark::Conflicted => 3,
        RowMark::Ignored => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::tree_icon;

    /// Every kind the core names has its own icon in `side-panel.slint`; anything else is a
    /// folder.
    #[test]
    fn each_tree_glyph_has_its_icon() {
        let kinds = [
            '\u{E8B7}', '\u{E704}', '\u{E968}', '\u{E735}', '\u{E7F4}', '\u{E756}',
        ];
        let icons: Vec<i32> = kinds.into_iter().map(tree_icon).collect();
        assert_eq!(icons, [0, 1, 2, 3, 4, 5]);
    }
}
