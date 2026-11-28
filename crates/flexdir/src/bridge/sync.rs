//! Projection -> Slint. Only what differs from the projection already on screen is set, and
//! the item area's model holds the visible window alone (tens of rows for any folder size).
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use flexdir_core::command::{BarItem, MenuId, TOOLBAR};
use flexdir_core::layout::{TOOL_BUTTON_WIDTH, TOOL_SEPARATOR_WIDTH};
use flexdir_core::msg::{Input, Msg};
use flexdir_core::view::{
    AppView, ButtonAction, CellKind, CellView, ItemAreaView, PaneView, StatusBarView, ToolItemView,
};
use flexdir_core::viewmode;
use slint::{Model, ModelRc, VecModel};

use super::images::Images;
use super::{active_pane, icons, Bridge};
use crate::{pending, ui};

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
        ToolItemView::Button { button, .. } => {
            let runs = match button.action {
                ButtonAction::Run(cmd) => pending::core_runs(cmd),
                ButtonAction::Open(_) => true,
            };
            icons::button(index, button, button.enabled && runs)
        }
    }
}

impl Bridge {
    pub fn sync(&self, view: &AppView) {
        let lost_editor = {
            let mut shown = self.shown.borrow_mut();
            let old = shown.as_ref();
            let ui = &self.ui;
            if old.map(|o| o.dark) != Some(view.dark) {
                self.show_theme(view.dark);
            }
            if old.map(|o| o.split) != Some(view.split) {
                ui.set_split(i32::from(view.split));
                ui.set_status_split(format!("{}분할", view.split).into());
            }
            if old.map(|o| o.tree.visible) != Some(view.tree.visible) {
                ui.set_panel_open(view.tree.visible);
            }
            if old.map(|o| &o.status) != Some(&view.status) {
                self.show_status(&view.status);
            }
            let mut lost_editor = None;
            if let Some(pane) = active_pane(view) {
                let before = old.and_then(active_pane);
                if before != Some(pane) {
                    self.show_pane(before, pane);
                }
                let drawn = pane.area.cells.iter().any(|c| c.renaming);
                if pane.area.rename.is_some() && !drawn {
                    lost_editor = Some(pane.area.tab);
                }
            }
            *shown = Some(view.clone());
            lost_editor
        };
        // The cell under the editor scrolled out of the drawn window and took the text box
        // with it: that is the editor losing focus.
        if let Some(tab) = lost_editor {
            self.send(Msg::Input(Input::RenameFocusLost { tab }));
        }
    }

    /// The width the tab row has for tools as the screen holds it now, for a pane that was
    /// not on screen yet when the row first measured itself.
    pub(crate) fn report_toolbar_width(&self) {
        if let Some((pane, _)) = self.active() {
            let width = self.ui.get_tools_width() + nav_row_width();
            self.send(Msg::Input(Input::ToolbarWidth { pane, width }));
        }
    }

    fn show_status(&self, status: &StatusBarView) {
        self.ui.set_status_left(status.left.as_str().into());
        self.ui.set_status_free(status.right.as_str().into());
        self.ui.set_status_error(status.error);
    }

    fn show_pane(&self, old: Option<&PaneView>, pane: &PaneView) {
        let ui = &self.ui;
        if old.map(|o| &o.tabs) != Some(&pane.tabs) {
            let chips = pane.tabs.iter().map(|t| ui::TabChip {
                title: t.title.as_str().into(),
                active: t.active,
                pinned: t.pinned,
                closable: t.closable,
                width: t.width,
            });
            self.tabs.set_vec(chips.collect::<Vec<_>>());
        }
        if old.map(|o| &o.toolbar) != Some(&pane.toolbar) {
            let items = pane.toolbar.iter().enumerate();
            let (nav, tab): (Vec<_>, Vec<_>) = items.partition(|(i, item)| in_nav_row(*i, item));
            let model = |items: Vec<(usize, &ToolItemView)>| -> Vec<ui::ToolItem> {
                items.into_iter().map(|(i, item)| tool(i, item)).collect()
            };
            self.nav_tools.set_vec(model(nav));
            self.tab_tools.set_vec(model(tab));
        }
        if old.map(|o| &o.address) != Some(&pane.address) {
            let last = pane.address.segments.len().saturating_sub(1);
            let crumbs = pane.address.segments.iter().enumerate();
            let crumbs = crumbs.map(|(i, (label, _, _))| ui::Crumb {
                label: label.as_str().into(),
                last: i == last,
            });
            self.crumbs.set_vec(crumbs.collect::<Vec<_>>());
            ui.set_address_text(pane.address.text.as_str().into());
            ui.set_address_editing(pane.address.editing);
        }
        if old.map(|o| o.columns) != Some(pane.columns) {
            ui.set_details(pane.columns.is_some());
            if let Some([name, size, kind, modified]) = pane.columns {
                ui.set_columns(ui::Columns {
                    name,
                    size,
                    kind,
                    modified,
                });
            }
        }
        if old.map(|o| o.sort_indicator) != Some(pane.sort_indicator) {
            let (column, descending) = pane.sort_indicator.unwrap_or((u8::MAX, false));
            ui.set_sort_column(i32::from(column));
            ui.set_sort_descending(descending);
        }
        if old.map(|o| o.empty_text) != Some(pane.empty_text) {
            ui.set_empty_text(pane.empty_text.unwrap_or_default().into());
        }
        self.show_area(old.map(|o| &o.area), &pane.area);
    }

    fn show_area(&self, old: Option<&ItemAreaView>, area: &ItemAreaView) {
        let ui = &self.ui;
        if old.map(|o| o.mode) != Some(area.mode) {
            let spec = viewmode::spec(area.mode);
            ui.set_status_view(spec.label.into());
            ui.set_template(spec.cell_template.into());
        }
        if old.map(|o| o.content_size) != Some(area.content_size) {
            ui.set_content_width(area.content_size.0);
            ui.set_content_height(area.content_size.1);
        }
        // The core moved the list (focus follows, scroll keeping): the scroll view follows.
        // Its own offsets are zero or negative.
        if area.offset != self.reported.get() {
            self.reported.set(area.offset);
            ui.set_scroll_x(-area.offset.0);
            ui.set_scroll_y(-area.offset.1);
        }
        if old.map(|o| &o.cells) != Some(&area.cells) {
            let images = self.images.borrow();
            self.rows.borrow_mut().show(&area.cells, &images);
        }
        if old.map(|o| o.marquee) != Some(area.marquee) {
            ui.set_marquee(area.marquee.map_or_else(ui::Frame::default, |r| ui::Frame {
                shown: true,
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            }));
        }
        let editor = |a: &ItemAreaView| {
            let cell = a.cells.iter().find(|c| c.renaming)?;
            Some((a.rename.clone()?, cell.rect))
        };
        let (was, now) = (old.and_then(editor), editor(area));
        if was != now {
            ui.set_rename(now.map_or_else(ui::RenameBox::default, |(rename, rect)| {
                ui::RenameBox {
                    open: true,
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                    text: rename.text.as_str().into(),
                    select_from: i32::try_from(rename.select.0).unwrap_or(0),
                    select_to: i32::try_from(rename.select.1).unwrap_or(i32::MAX),
                }
            }));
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

type Place = (u32, u32);

fn place(cell: &CellView) -> Place {
    (cell.rect.x.to_bits(), cell.rect.y.to_bits())
}

impl Rows {
    pub(super) fn model(&self) -> ModelRc<ui::Cell> {
        ModelRc::from(self.model.clone())
    }

    fn show(&mut self, cells: &[CellView], images: &Images) {
        let wanted: HashMap<Place, &CellView> = cells.iter().map(|c| (place(c), c)).collect();
        let mut kept: HashSet<Place> = HashSet::new();
        let mut free = Vec::new();
        for (i, row) in self.shown.iter_mut().enumerate() {
            match wanted.get(&place(row)) {
                Some(&cell) => {
                    kept.insert(place(cell));
                    if row != cell {
                        *row = cell.clone();
                        self.model.set_row_data(i, slint_cell(cell, images));
                    }
                }
                None => free.push(i),
            }
        }
        for cell in cells.iter().filter(|c| !kept.contains(&place(c))) {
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
    }
}
