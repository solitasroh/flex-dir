//! Projection -> Slint. Only what differs from the projection already on screen is set, and
//! the item area's model holds the visible window alone (tens of rows for any folder size).
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use flexdir_core::view::{AppView, CellKind, CellView, PaneView, StatusBarView};
use flexdir_core::viewmode;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{active_pane, Bridge};
use crate::ui;

impl Bridge {
    pub fn sync(&self, view: &AppView) {
        let mut shown = self.shown.borrow_mut();
        let old = shown.as_ref();
        let ui = &self.ui;
        if old.map(|o| o.dark) != Some(view.dark) {
            ui.global::<ui::Theme>().set_dark(view.dark);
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
        if let Some(pane) = active_pane(view) {
            let before = old.and_then(active_pane);
            if before != Some(pane) {
                self.show_pane(before, pane);
            }
        }
        *shown = Some(view.clone());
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
        if old.map(|o| o.area.mode) != Some(pane.area.mode) {
            ui.set_status_view(viewmode::spec(pane.area.mode).label.into());
        }
        if old.map(|o| o.area.content_size) != Some(pane.area.content_size) {
            ui.set_content_height(pane.area.content_size.1);
        }
        if old.map(|o| &o.area.cells) != Some(&pane.area.cells) {
            self.rows.borrow_mut().show(&pane.area.cells);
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

    fn show(&mut self, cells: &[CellView]) {
        let wanted: HashMap<Place, &CellView> = cells.iter().map(|c| (place(c), c)).collect();
        let mut kept: HashSet<Place> = HashSet::new();
        let mut free = Vec::new();
        for (i, row) in self.shown.iter_mut().enumerate() {
            match wanted.get(&place(row)) {
                Some(&cell) => {
                    kept.insert(place(cell));
                    if row != cell {
                        *row = cell.clone();
                        self.model.set_row_data(i, slint_cell(cell));
                    }
                }
                None => free.push(i),
            }
        }
        for cell in cells.iter().filter(|c| !kept.contains(&place(c))) {
            match free.pop() {
                Some(i) => {
                    self.shown[i] = cell.clone();
                    self.model.set_row_data(i, slint_cell(cell));
                }
                None => {
                    self.shown.push(cell.clone());
                    self.model.push(slint_cell(cell));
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

fn slint_cell(cell: &CellView) -> ui::Cell {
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
        count,
        collapsed,
    }
}
