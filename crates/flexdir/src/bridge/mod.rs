//! Between the core and Slint, both ways. `sync` puts a projection on the screen, `input`
//! turns Slint callbacks into `Msg`, `run` performs the core's UI actions. No decisions:
//! an `if` here is about Slint or the window, never about what the app should do.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir_core::effect::UiAction;
use flexdir_core::state::{PaneId, TabId};
use flexdir_core::view::{AppView, PaneView};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::ui;

pub mod input;
mod sync;

pub struct Bridge {
    ui: ui::Main,
    /// The projection on screen. Callbacks carry "the n-th of what is shown" and are
    /// resolved against it.
    shown: RefCell<Option<AppView>>,
    tabs: Rc<VecModel<ui::TabChip>>,
    crumbs: Rc<VecModel<ui::Crumb>>,
    rows: RefCell<sync::Rows>,
}

/// The one pane the screen draws for now.
fn active_pane(view: &AppView) -> Option<&PaneView> {
    view.panes.iter().find(|p| p.active)
}

impl Bridge {
    pub fn new(ui: &ui::Main) -> Bridge {
        let tabs = Rc::new(VecModel::default());
        let crumbs = Rc::new(VecModel::default());
        let rows = sync::Rows::default();
        ui.set_tabs(ModelRc::from(tabs.clone()));
        ui.set_crumbs(ModelRc::from(crumbs.clone()));
        ui.set_cells(rows.model());
        Bridge {
            ui: ui.clone_strong(),
            shown: RefCell::new(None),
            tabs,
            crumbs,
            rows: RefCell::new(rows),
        }
    }

    /// The pane the screen draws and its active tab.
    fn active(&self) -> Option<(PaneId, TabId)> {
        let shown = self.shown.borrow();
        let pane = active_pane(shown.as_ref()?)?;
        Some((pane.id, pane.area.tab))
    }

    /// The path a click on the `index`-th breadcrumb opens.
    fn crumb_path(&self, index: usize) -> Option<String> {
        let shown = self.shown.borrow();
        let pane = active_pane(shown.as_ref()?)?;
        let (_, path, _) = pane.address.segments.get(index)?;
        Some(path.clone())
    }

    /// Runs on the UI thread after the step, with no `App` borrow held.
    pub fn run(&self, action: UiAction) {
        match action {
            UiAction::FocusList(_) => self.ui.invoke_focus_list(),
            UiAction::FocusAddress { .. } => self.ui.invoke_focus_address(),
            UiAction::PresentWindow => report(self.ui.show()),
            UiAction::HideWindow => report(self.ui.hide()),
            UiAction::QuitEventLoop => report(slint::quit_event_loop()),
            // Menus, drag-out, the rename editor, placement and the fatal exit belong to
            // the units that bring their rules.
            UiAction::ShowMenu { .. }
            | UiAction::DragOut { .. }
            | UiAction::FocusRenameEditor(_)
            | UiAction::ApplyPlacement
            | UiAction::Fatal { .. } => {}
        }
    }
}

fn report<E: std::fmt::Display>(result: Result<(), E>) {
    if let Err(e) = result {
        eprintln!("flex-dir: {e}");
    }
}
