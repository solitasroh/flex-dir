//! Between the core and Slint, both ways. `sync` puts a projection on the screen, `input`
//! turns Slint callbacks into `Msg`, `run` performs the core's UI actions. No decisions:
//! an `if` here is about Slint or the window, never about what the app should do.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use flexdir_core::command::Command;
use flexdir_core::effect::UiAction;
use flexdir_core::location::Location;
use flexdir_core::msg::{DropEffect, DropPoint, Input, Msg};
use flexdir_core::state::{PaneId, TabId};
use flexdir_core::view::{AppView, MenuRowView, MenuView, PaneView, ToolItemView};
use flexdir_core::viewmode::Point;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{pending, ui};

mod icons;
pub mod images;
pub mod input;
mod sync;

/// Shows a native menu at a screen point (physical pixels) and answers the command of the
/// row that was picked. May block in the menu's modal loop.
pub type MenuHost = Box<dyn Fn(&MenuView, (i32, i32)) -> Option<Command>>;

/// Runs the OS drag loop for these paths until the button is let go.
pub type DragHost = Box<dyn Fn(&[Location])>;

/// Where a message goes: the runtime's inbox.
type Dispatch = Rc<dyn Fn(Msg)>;

pub struct Bridge {
    ui: ui::Main,
    /// The projection on screen. Callbacks carry "the n-th of what is shown" and are
    /// resolved against it.
    shown: RefCell<Option<AppView>>,
    tabs: Rc<VecModel<ui::TabChip>>,
    crumbs: Rc<VecModel<ui::Crumb>>,
    tab_tools: Rc<VecModel<ui::ToolItem>>,
    nav_tools: Rc<VecModel<ui::ToolItem>>,
    rows: RefCell<sync::Rows>,
    images: RefCell<images::Images>,
    /// The virtual key of the key press Slint is about to report.
    virtual_key: Cell<Option<u16>>,
    /// The scroll offset the screen last told the core.
    reported: Cell<(f32, f32)>,
    /// Where the pointer last was in the item area, for the release a drag loop swallows.
    pointer_at: Cell<(f32, f32)>,
    os_dark: Cell<bool>,
    dispatch: RefCell<Option<Dispatch>>,
    menus: RefCell<Option<MenuHost>>,
    drags: RefCell<Option<DragHost>>,
}

/// The one pane the screen draws for now.
fn active_pane(view: &AppView) -> Option<&PaneView> {
    view.panes.iter().find(|p| p.active)
}

/// The command a menu row runs, rows of submenus included.
pub fn menu_commands(rows: &[MenuRowView]) -> Vec<Command> {
    let mut out = Vec::new();
    for row in rows {
        match row {
            MenuRowView::Item { cmd, .. } => out.push(*cmd),
            MenuRowView::Separator => {}
            MenuRowView::Submenu { rows, .. } => out.extend(menu_commands(rows)),
        }
    }
    out
}

impl Bridge {
    pub fn new(ui: &ui::Main) -> Bridge {
        let tabs = Rc::new(VecModel::default());
        let crumbs = Rc::new(VecModel::default());
        let tab_tools = Rc::new(VecModel::default());
        let nav_tools = Rc::new(VecModel::default());
        let rows = sync::Rows::default();
        ui.set_tabs(ModelRc::from(tabs.clone()));
        ui.set_crumbs(ModelRc::from(crumbs.clone()));
        ui.set_tab_tools(ModelRc::from(tab_tools.clone()));
        ui.set_nav_tools(ModelRc::from(nav_tools.clone()));
        ui.set_cells(rows.model());
        Bridge {
            ui: ui.clone_strong(),
            shown: RefCell::new(None),
            tabs,
            crumbs,
            tab_tools,
            nav_tools,
            rows: RefCell::new(rows),
            images: RefCell::new(images::Images::default()),
            virtual_key: Cell::new(None),
            reported: Cell::new((0.0, 0.0)),
            pointer_at: Cell::new((0.0, 0.0)),
            os_dark: Cell::new(false),
            dispatch: RefCell::new(None),
            menus: RefCell::new(None),
            drags: RefCell::new(None),
        }
    }

    /// The virtual key of a key press, from the window's `WM_KEYDOWN`/`WM_SYSKEYDOWN`, before
    /// Slint reports that press. Shortcuts match on it: Slint only tells the character the
    /// key made (`Ctrl+Shift+1` arrives as `!`).
    pub fn virtual_key_down(&self, vk: u16) {
        self.virtual_key.set(Some(vk));
    }

    /// The OS apps theme, read by the window at start and whenever the system says it changed.
    pub fn set_os_dark(&self, dark: bool) {
        self.os_dark.set(dark);
        let projected = self.shown.borrow().as_ref().is_some_and(|v| v.dark);
        self.show_theme(projected);
    }

    pub fn set_menu_host(&self, host: impl Fn(&MenuView, (i32, i32)) -> Option<Command> + 'static) {
        *self.menus.borrow_mut() = Some(Box::new(host));
    }

    pub fn set_drag_host(&self, host: impl Fn(&[Location]) + 'static) {
        *self.drags.borrow_mut() = Some(Box::new(host));
    }

    fn show_theme(&self, projected: bool) {
        let dark = pending::dark(projected, self.os_dark.get());
        self.ui.global::<ui::Theme>().set_dark(dark);
    }

    fn send(&self, msg: Msg) {
        let dispatch = self.dispatch.borrow().clone();
        if let Some(dispatch) = dispatch {
            dispatch(msg);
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

    /// The `index`-th item of the toolbar on screen.
    fn tool(&self, index: usize) -> Option<ToolItemView> {
        let shown = self.shown.borrow();
        active_pane(shown.as_ref()?)?.toolbar.get(index).cloned()
    }

    /// A point of the window (logical pixels) as a screen point in physical pixels.
    fn screen_point(&self, (x, y): (f32, f32)) -> (i32, i32) {
        let window = self.ui.window();
        let (origin, scale) = (window.position(), window.scale_factor());
        (
            origin.x + (x * scale).round() as i32,
            origin.y + (y * scale).round() as i32,
        )
    }

    /// The item area's viewport in window coordinates: origin, then size.
    fn item_view(&self) -> ((f32, f32), (f32, f32)) {
        let ui = &self.ui;
        (
            (ui.get_view_x(), ui.get_view_y()),
            (ui.get_view_width(), ui.get_view_height()),
        )
    }

    /// What a point of the window (logical pixels) is over, for a file drag. The tree takes
    /// no drop yet: it shows nothing to drop on.
    pub fn drop_point(&self, (x, y): (f32, f32)) -> DropPoint {
        let ((left, top), (width, height)) = self.item_view();
        let inside = x >= left && x < left + width && y >= top && y < top + height;
        match self.active() {
            Some((_, tab)) if inside => DropPoint::Item {
                tab,
                at: Point {
                    x: x - left,
                    y: y - top,
                },
            },
            _ => DropPoint::Nowhere,
        }
    }

    /// Files let go over the window. Returns at once; the source's drag loop waits for it.
    pub fn files_dropped(&self, paths: Vec<Vec<u16>>, at: DropPoint, effect: DropEffect) {
        self.send(Msg::Input(Input::FilesDropped { paths, at, effect }));
    }

    /// Runs on the UI thread after the step, with no `App` borrow held.
    pub fn run(&self, action: UiAction) {
        let ui = &self.ui;
        match action {
            UiAction::FocusList(_) => ui.invoke_focus_list(),
            // An open box does not notice the property it is drawn from staying true.
            UiAction::FocusAddress { .. } => {
                ui.set_address_focus_requests(ui.get_address_focus_requests().wrapping_add(1))
            }
            UiAction::FocusRenameEditor(_) => {
                ui.set_rename_focus_requests(ui.get_rename_focus_requests().wrapping_add(1))
            }
            UiAction::ShowMenu { menu, at } => self.show_menu(&menu, at),
            UiAction::DragOut { paths } => self.drag_out(&paths),
            UiAction::PresentWindow => report(ui.show()),
            UiAction::HideWindow => report(ui.hide()),
            UiAction::QuitEventLoop => report(slint::quit_event_loop()),
            // Window placement and the fatal exit come with the lifecycle rules.
            UiAction::ApplyPlacement | UiAction::Fatal { .. } => {}
        }
    }

    fn show_menu(&self, menu: &MenuView, at: (i32, i32)) {
        if menu.rows.is_empty() {
            return;
        }
        let picked = match &*self.menus.borrow() {
            Some(host) => host(menu, at),
            None => None,
        };
        if let Some(cmd) = picked.filter(|&cmd| pending::core_runs(cmd)) {
            self.send(Msg::Command {
                cmd,
                target: menu.target,
            });
        }
    }

    fn drag_out(&self, paths: &[Location]) {
        if let Some(host) = &*self.drags.borrow() {
            host(paths);
        }
        // The OS loop took the button's release; Slint and the core still wait for it.
        let ((left, top), _) = self.item_view();
        let (x, y) = self.pointer_at.get();
        self.ui
            .window()
            .dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position: slint::LogicalPosition::new(left + x, top + y),
                button: slint::platform::PointerEventButton::Left,
            });
    }
}

fn report<E: std::fmt::Display>(result: Result<(), E>) {
    if let Err(e) = result {
        eprintln!("flex-dir: {e}");
    }
}

#[cfg(test)]
mod tests {
    use flexdir_core::command::Command;
    use flexdir_core::sort::SortKey;
    use flexdir_core::view::MenuRowView;
    use flexdir_core::viewmode::ViewMode;

    use super::menu_commands;

    fn item(cmd: Command) -> MenuRowView {
        MenuRowView::Item {
            cmd,
            label: String::new(),
            checked: false,
            enabled: true,
            image: None,
        }
    }

    #[test]
    fn menu_rows_are_numbered_through_submenus_and_past_separators() {
        let rows = [
            item(Command::Refresh),
            MenuRowView::Separator,
            MenuRowView::Submenu {
                label: "보기 모드".into(),
                rows: vec![
                    item(Command::ViewAs(ViewMode::Details)),
                    item(Command::ViewAs(ViewMode::List)),
                ],
            },
            item(Command::GroupBy(Some(SortKey::Type))),
        ];
        assert_eq!(
            menu_commands(&rows),
            [
                Command::Refresh,
                Command::ViewAs(ViewMode::Details),
                Command::ViewAs(ViewMode::List),
                Command::GroupBy(Some(SortKey::Type)),
            ]
        );
    }
}
