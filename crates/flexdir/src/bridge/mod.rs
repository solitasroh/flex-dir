//! Between the core and Slint, both ways. `sync` puts a projection on the screen, `input`
//! turns Slint callbacks into `Msg`, `run` performs the core's UI actions. No decisions:
//! an `if` here is about Slint or the window, never about what the app should do.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use flexdir_core::command::Command;
use flexdir_core::effect::UiAction;
use flexdir_core::location::Location;
use flexdir_core::msg::{DropEffect, DropPoint, Input, Msg};
use flexdir_core::state::{NodeId, PaneId, Pixels, TabId};
use flexdir_core::view::{AppView, MenuRowView, MenuView, PaneView, ToolItemView};
use flexdir_core::viewmode::Point;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::ui;

mod icons;
pub mod images;
pub mod input;
mod panel;
mod sync;
mod tabdrag;

/// The pane places of the window (`pane0`..`pane3` of `main.slint`).
pub const PLACES: usize = 4;

/// Shows a native menu at a screen point (physical pixels) and answers the command of the
/// row that was picked. May block in the menu's modal loop.
pub type MenuHost = Box<dyn Fn(&MenuView, (i32, i32)) -> Option<Command>>;

/// Runs the OS drag loop for these paths until the button is let go.
pub type DragHost = Box<dyn Fn(&[Location])>;

/// Performs a caption button on the OS window: 0 minimize, 1 maximize or restore, 2 close.
pub type CaptionHost = Rc<dyn Fn(i32)>;

/// Where a message goes: the runtime's inbox.
type Dispatch = Rc<dyn Fn(Msg)>;

/// What one pane place holds on screen: its small models, the scalar part as last set, and
/// what the bridge last told the core about it.
struct Place {
    tabs: Rc<VecModel<ui::TabChip>>,
    crumbs: Rc<VecModel<ui::Crumb>>,
    tab_tools: Rc<VecModel<ui::ToolItem>>,
    nav_tools: Rc<VecModel<ui::ToolItem>>,
    rows: RefCell<sync::Rows>,
    data: RefCell<ui::PaneData>,
    /// The scroll offset the screen last told the core.
    reported: Cell<(f32, f32)>,
    /// The pane the widths were told for, the toolbar's width and the tab strip's.
    widths: Cell<Option<(PaneId, f32, f32)>>,
    address_requests: Cell<i32>,
    search_requests: Cell<i32>,
    rename_requests: Cell<i32>,
}

impl Place {
    fn new() -> Place {
        Place {
            tabs: Rc::new(VecModel::default()),
            crumbs: Rc::new(VecModel::default()),
            tab_tools: Rc::new(VecModel::default()),
            nav_tools: Rc::new(VecModel::default()),
            rows: RefCell::new(sync::Rows::default()),
            data: RefCell::new(ui::PaneData::default()),
            reported: Cell::new((0.0, 0.0)),
            widths: Cell::new(None),
            address_requests: Cell::new(0),
            search_requests: Cell::new(0),
            rename_requests: Cell::new(0),
        }
    }
}

pub struct Bridge {
    ui: ui::Main,
    /// The projection on screen. Callbacks carry "the n-th of what is shown" and are
    /// resolved against it.
    shown: RefCell<Option<AppView>>,
    places: [Place; PLACES],
    tree: Rc<VecModel<ui::TreeRow>>,
    favorites: Rc<VecModel<ui::TreeRow>>,
    settings: Rc<VecModel<ui::SettingLine>>,
    images: RefCell<images::Images>,
    /// Pixels of the pictures the menu about to open names, for the host that draws it.
    menu_images: RefCell<HashMap<usize, Pixels>>,
    /// The virtual key of the key press Slint is about to report.
    virtual_key: Cell<Option<u16>>,
    /// The place and the point of the last pointer event in an item area, for the release a
    /// drag loop swallows.
    pointer_at: Cell<(usize, (f32, f32))>,
    /// How far a pressed tab moves before it is dragged (the system's drag distances).
    drag_threshold: Cell<(f32, f32)>,
    tab_drag: RefCell<Option<tabdrag::TabDrag>>,
    dispatch: RefCell<Option<Dispatch>>,
    menus: RefCell<Option<MenuHost>>,
    drags: RefCell<Option<DragHost>>,
    captions: RefCell<Option<CaptionHost>>,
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

/// The picture keys a menu's rows name, rows of submenus included.
fn menu_pictures(rows: &[MenuRowView], out: &mut Vec<usize>) {
    for row in rows {
        match row {
            MenuRowView::Item { image, .. } => out.extend(*image),
            MenuRowView::Separator => {}
            MenuRowView::Submenu { rows, .. } => menu_pictures(rows, out),
        }
    }
}

/// Rewrites the rows that differ. A model of the same length keeps its elements on screen,
/// and with them a press or an open editor that is in progress.
fn put<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        return model.set_vec(rows);
    }
    for (i, row) in rows.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}

fn inside((x, y): (f32, f32), (left, top): (f32, f32), (width, height): (f32, f32)) -> bool {
    x >= left && x < left + width && y >= top && y < top + height
}

impl Bridge {
    pub fn new(ui: &ui::Main) -> Bridge {
        let places = std::array::from_fn(|_| Place::new());
        let tree = Rc::new(VecModel::default());
        let favorites = Rc::new(VecModel::default());
        let settings = Rc::new(VecModel::default());
        ui.set_tree_rows(ModelRc::from(tree.clone()));
        ui.set_favorite_rows(ModelRc::from(favorites.clone()));
        ui.set_settings_lines(ModelRc::from(settings.clone()));
        Bridge {
            ui: ui.clone_strong(),
            shown: RefCell::new(None),
            places,
            tree,
            favorites,
            settings,
            images: RefCell::new(images::Images::default()),
            menu_images: RefCell::new(HashMap::new()),
            virtual_key: Cell::new(None),
            pointer_at: Cell::new((0, (0.0, 0.0))),
            drag_threshold: Cell::new((4.0, 4.0)),
            tab_drag: RefCell::new(None),
            dispatch: RefCell::new(None),
            menus: RefCell::new(None),
            drags: RefCell::new(None),
            captions: RefCell::new(None),
        }
    }

    /// The virtual key of a key press, from the window's `WM_KEYDOWN`/`WM_SYSKEYDOWN`, before
    /// Slint reports that press. Shortcuts match on it: Slint only tells the character the
    /// key made (`Ctrl+Shift+1` arrives as `!`).
    pub fn virtual_key_down(&self, vk: u16) {
        self.virtual_key.set(Some(vk));
    }

    /// The drag distances a pressed tab moves past before it is dragged, in the logical
    /// units the screen reports positions in (`Env::drag_threshold`), not device pixels.
    pub fn set_drag_threshold(&self, threshold: (f32, f32)) {
        self.drag_threshold.set(threshold);
    }

    pub fn set_menu_host(&self, host: impl Fn(&MenuView, (i32, i32)) -> Option<Command> + 'static) {
        *self.menus.borrow_mut() = Some(Box::new(host));
    }

    pub fn set_drag_host(&self, host: impl Fn(&[Location]) + 'static) {
        *self.drags.borrow_mut() = Some(Box::new(host));
    }

    pub fn set_caption_host(&self, host: impl Fn(i32) + 'static) {
        *self.captions.borrow_mut() = Some(Rc::new(host));
    }

    /// Hands a message to the runtime, as a callback of the screen does. For what the window
    /// itself sees: the system theme changing, the window shown or deactivated.
    pub fn send(&self, msg: Msg) {
        let dispatch = self.dispatch.borrow().clone();
        if let Some(dispatch) = dispatch {
            dispatch(msg);
        }
    }

    /// The pixels of a picture the menu being shown names, for the host that draws the menu.
    pub fn menu_image(&self, key: usize) -> Option<Pixels> {
        self.menu_images.borrow().get(&key).cloned()
    }

    /// Makes the pictures `view` and the menus among `actions` name ready, asking `pixels`
    /// for those not seen before, and lets go of the ones no cell names any more.
    pub fn load_images(
        &self,
        view: &AppView,
        actions: &[UiAction],
        pixels: impl Fn(usize) -> Option<Pixels>,
    ) {
        let cells = view.panes.iter().flat_map(|p| &p.area.cells);
        let named: std::collections::HashSet<usize> = cells.filter_map(|c| c.image).collect();
        let mut images = self.images.borrow_mut();
        for &key in &named {
            if images.named(key).is_none() {
                if let Some(pixels) = pixels(key) {
                    images.of(&pixels);
                }
            }
        }
        images.keep(|key| named.contains(&key));

        let mut wanted = Vec::new();
        for action in actions {
            if let UiAction::ShowMenu { menu, .. } = action {
                menu_pictures(&menu.rows, &mut wanted);
            }
        }
        if !wanted.is_empty() {
            let found = wanted
                .into_iter()
                .filter_map(|key| Some((key, pixels(key)?)));
            *self.menu_images.borrow_mut() = found.collect();
        }
    }

    fn pane_in(view: &AppView, place: usize) -> Option<&PaneView> {
        view.panes.get(place)
    }

    /// The pane at a place and its active tab.
    fn pane_at(&self, place: usize) -> Option<(PaneId, TabId)> {
        let shown = self.shown.borrow();
        let pane = Self::pane_in(shown.as_ref()?, place)?;
        Some((pane.id, pane.area.tab))
    }

    /// The place of the active pane.
    fn active_place(&self) -> Option<usize> {
        let shown = self.shown.borrow();
        shown.as_ref()?.panes.iter().position(|p| p.active)
    }

    /// The place whose pane shows `tab` as its active tab.
    fn place_showing(&self, tab: TabId) -> Option<usize> {
        let shown = self.shown.borrow();
        shown.as_ref()?.panes.iter().position(|p| p.area.tab == tab)
    }

    /// The `index`-th tab of the strip at a place.
    fn tab_at(&self, place: usize, index: usize) -> Option<TabId> {
        let shown = self.shown.borrow();
        let pane = Self::pane_in(shown.as_ref()?, place)?;
        Some(pane.tabs.get(index)?.id)
    }

    /// The path a click on the `index`-th breadcrumb opens.
    fn crumb_path(&self, place: usize, index: usize) -> Option<String> {
        let shown = self.shown.borrow();
        let pane = Self::pane_in(shown.as_ref()?, place)?;
        let (_, path, _) = pane.address.segments.get(index)?;
        Some(path.clone())
    }

    /// The `index`-th item of the toolbar at a place.
    fn tool_item(&self, place: usize, index: usize) -> Option<ToolItemView> {
        let shown = self.shown.borrow();
        let pane = Self::pane_in(shown.as_ref()?, place)?;
        pane.toolbar.get(index).cloned()
    }

    /// The node of the `index`-th row of a side panel (0 the tree, 1 the favorites), and
    /// whether that row is open.
    fn node_at(&self, panel: i32, index: usize) -> Option<(NodeId, bool)> {
        let shown = self.shown.borrow();
        let view = shown.as_ref()?;
        let rows = if panel == 0 {
            &view.tree.rows
        } else {
            &view.favorites
        };
        let row = rows.get(index)?;
        Some((row.node, row.expanded))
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

    /// The item area's viewport at a place in window coordinates: origin, then size.
    fn item_view(&self, place: usize) -> ((f32, f32), (f32, f32)) {
        let (ui, i) = (&self.ui, place as i32);
        (
            (ui.invoke_view_x(i), ui.invoke_view_y(i)),
            (ui.invoke_view_width(i), ui.invoke_view_height(i)),
        )
    }

    /// The tabs' part of the tab row at a place in window coordinates: origin, then size.
    fn tab_row(&self, place: usize) -> ((f32, f32), (f32, f32)) {
        let (ui, i) = (&self.ui, place as i32);
        let height = ui.global::<ui::Theme>().get_tab_height();
        (
            (ui.invoke_tabs_x(i), ui.invoke_tabs_y(i)),
            (ui.invoke_tabs_width(i), height),
        )
    }

    /// The place whose pane a point of the window is over.
    fn place_under(&self, at: (f32, f32)) -> Option<usize> {
        let (ui, shown) = (&self.ui, self.shown.borrow());
        let count = shown.as_ref()?.panes.len();
        (0..count).find(|&place| {
            let i = place as i32;
            let origin = (ui.invoke_pane_x(i), ui.invoke_pane_y(i));
            inside(
                at,
                origin,
                (ui.invoke_pane_width(i), ui.invoke_pane_height(i)),
            )
        })
    }

    /// What a point of the window (logical pixels) is over, for a file drag: a pane's item
    /// area, a tab row, or the side panel, which takes a drop anywhere as a new favorite.
    pub fn drop_point(&self, at: (f32, f32)) -> DropPoint {
        let panes = self.shown.borrow().as_ref().map_or(0, |v| v.panes.len());
        for place in 0..panes {
            let Some((pane, tab)) = self.pane_at(place) else {
                continue;
            };
            let (origin, size) = self.tab_row(place);
            if inside(at, origin, size) {
                return DropPoint::TabStrip(pane);
            }
            let (origin, size) = self.item_view(place);
            if inside(at, origin, size) {
                return DropPoint::Item {
                    tab,
                    at: Point {
                        x: at.0 - origin.0,
                        y: at.1 - origin.1,
                    },
                };
            }
        }
        let ui = &self.ui;
        let side = (ui.get_side_shown_width(), ui.get_side_height());
        if ui.get_side() != 0 && inside(at, (ui.get_side_x(), ui.get_side_y()), side) {
            return DropPoint::Tree;
        }
        DropPoint::Nowhere
    }

    /// The folder a drop at `point` is weighed against: the one the pane under it shows.
    pub fn drop_folder(&self, point: &DropPoint) -> Option<Location> {
        let DropPoint::Item { tab, .. } = point else {
            return None;
        };
        let shown = self.shown.borrow();
        let panes = shown.as_ref()?.panes.iter();
        let mut under = panes.filter(|p| p.tabs.iter().any(|t| t.id == *tab));
        under.next()?.folder.clone()
    }

    /// Files let go over the window. Returns at once; the source's drag loop waits for it.
    pub fn files_dropped(&self, paths: Vec<Vec<u16>>, at: DropPoint, effect: DropEffect) {
        self.send(Msg::Input(Input::FilesDropped { paths, at, effect }));
    }

    /// A mouse back or forward button pressed at a point of the window (logical pixels),
    /// wherever that is: the pane under it moves, or the active one when there is none.
    pub fn nav_button(&self, at: (f32, f32), forward: bool) {
        let pane = self
            .place_under(at)
            .and_then(|place| self.pane_at(place))
            .map(|(pane, _)| pane);
        self.send(Msg::Input(Input::NavButton { pane, forward }));
    }

    /// Runs on the UI thread after the step, with no `App` borrow held.
    pub fn run(&self, action: UiAction) {
        let ui = &self.ui;
        match action {
            UiAction::FocusList(tab) => {
                if let Some(place) = self.place_showing(tab) {
                    ui.invoke_focus_list(place as i32);
                }
            }
            // An open box does not notice the property it is drawn from staying true.
            UiAction::FocusAddress { tab, .. } => {
                if let Some(place) = self.place_showing(tab) {
                    let requests = &self.places[place].address_requests;
                    requests.set(requests.get().wrapping_add(1));
                    self.show_scalars(place);
                }
            }
            UiAction::FocusRenameEditor(tab) => {
                if let Some(place) = self.place_showing(tab) {
                    let requests = &self.places[place].rename_requests;
                    requests.set(requests.get().wrapping_add(1));
                    self.show_scalars(place);
                }
            }
            UiAction::FocusSearch(tab) => {
                if let Some(place) = self.place_showing(tab) {
                    let requests = &self.places[place].search_requests;
                    requests.set(requests.get().wrapping_add(1));
                    self.show_scalars(place);
                }
            }
            UiAction::ShowMenu { menu, at } => self.show_menu(&menu, at),
            UiAction::DragOut { paths } => self.drag_out(&paths),
            UiAction::PresentWindow => report(ui.show()),
            UiAction::HideWindow => report(ui.hide()),
            UiAction::QuitEventLoop => report(slint::quit_event_loop()),
            // The window's own: where it stands on which monitor, and the last line of a
            // process that ends.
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
        if let Some(cmd) = picked {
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
        let (place, (x, y)) = self.pointer_at.get();
        let ((left, top), _) = self.item_view(place);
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
