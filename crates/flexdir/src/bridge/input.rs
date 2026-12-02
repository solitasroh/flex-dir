//! Slint callbacks -> `Msg`. A callback says "the n-th of what is shown at that place"; the
//! bridge resolves it against the projection on screen and forwards. What the message means
//! is the core's.
use std::rc::Rc;

use flexdir_core::command::{self, Chord, Command, MenuId, Mods, Vk, Zone};
use flexdir_core::layout;
use flexdir_core::msg::{Axis, Button, Input, Life, Msg, PointerEv, Target};
use flexdir_core::settings::{self, Widget};
use flexdir_core::sort::SortKey;
use flexdir_core::state::TabId;
use flexdir_core::update::workspace::LOCATION_COLUMN;
use flexdir_core::view::{ButtonAction, CellKind, SettingRowView, ToolItemView};
use flexdir_core::viewmode::{Point, Viewport};
use slint::{CloseRequestResponse, ComponentHandle};

use super::Bridge;
use crate::ui;

/// The Details columns, in the order `pane.slint` numbers them.
const COLUMNS: [SortKey; 4] = [
    SortKey::Name,
    SortKey::Size,
    SortKey::Type,
    SortKey::Modified,
];

/// Room a Details cell takes beside its text, as `details-row.slint` draws it: the name
/// starts after the icon; the other columns pad 8 on each side. A header pads the same and
/// the one sorted by carries an arrow.
const NAME_CELL_ROOM: f32 = 38.0;
const CELL_ROOM: f32 = 16.0;
const SORT_ARROW_ROOM: f32 = 13.0;

/// What Slint's wheel event calls one notch, and what Windows does (`WHEEL_DELTA`), which is
/// the unit the core's tab strip counts in.
const SLINT_NOTCH: f32 = 60.0;
const WHEEL_DELTA: f32 = 120.0;

/// Caption buttons, in the order `titlebar.slint` numbers them.
const CLOSE: i32 = 2;

/// Activity bar icons, in the order `activity-bar.slint` numbers them; the panels come
/// first, as the projection's activity buttons do.
const SETTINGS: i32 = 2;

/// Notice bar buttons, in the order `notices.slint` numbers them.
const NOTICES: [Command; 3] = [
    Command::InstallUpdate,
    Command::DismissUpdate,
    Command::DismissCrash,
];

/// Pointer event kinds, in the order `item-area.slint` and `pane.slint` number them.
const DOWN: i32 = 0;
const UP: i32 = 1;
const MOVE: i32 = 2;

/// Pointer buttons, in the order `item-area.slint` numbers them; 0 is any other.
const BUTTONS: [Option<Button>; 6] = [
    None,
    Some(Button::Left),
    Some(Button::Right),
    Some(Button::Middle),
    Some(Button::Back),
    Some(Button::Forward),
];

/// Slint's own codes for keys that make no character (arrows, function keys).
const SLINT_SPECIAL_KEYS: std::ops::RangeInclusive<char> = '\u{F700}'..='\u{F8FF}';

/// What a single-line text input does itself with a key: editing, caret moves, clipboard,
/// and Enter, which it reports as `accepted`. The window lets these pass (design 5.4).
fn text_input_keeps(chord: Chord) -> bool {
    let m = chord.mods;
    let caret = [
        Vk::BACK,
        Vk::DELETE,
        Vk::RETURN,
        Vk::LEFT,
        Vk::RIGHT,
        Vk::UP,
        Vk::DOWN,
        Vk::HOME,
        Vk::END,
    ];
    let clipboard = b"ACVXZY".map(Vk::letter);
    (!m.alt && caret.contains(&chord.vk)) || (m.ctrl && !m.alt && clipboard.contains(&chord.vk))
}

/// The character a key press typed, as type-ahead takes it. A key held with Ctrl or Alt
/// types nothing.
fn typed(text: &str, mods: Mods) -> Option<char> {
    text.chars()
        .next()
        .filter(|c| !mods.ctrl && !mods.alt && !c.is_control() && !SLINT_SPECIAL_KEYS.contains(c))
}

/// One pointer event of an item area, as `item-area.slint` reports it.
struct ItemPointer {
    kind: i32,
    button: i32,
    /// In the area's viewport coordinates.
    at: Point,
    mods: Mods,
    left_down: bool,
    /// Whether the list had keyboard focus.
    focus: bool,
}

fn nth(index: i32) -> Option<usize> {
    usize::try_from(index).ok()
}

impl Bridge {
    fn input(&self, input: Option<Input>) {
        if let Some(input) = input {
            self.send(Msg::Input(input));
        }
    }

    fn command(&self, cmd: Command, target: Target) {
        self.send(Msg::Command { cmd, target });
    }

    /// A command for the pane at a place.
    fn pane_command(&self, place: i32, cmd: Command) {
        if let Some((pane, _)) = nth(place).and_then(|p| self.pane_at(p)) {
            self.command(cmd, Target::Pane(pane));
        }
    }

    fn active_tab_at(&self, place: i32) -> Option<TabId> {
        let (_, tab) = self.pane_at(nth(place)?)?;
        Some(tab)
    }

    fn strip_tab(&self, place: i32, index: i32) -> Option<TabId> {
        self.tab_at(nth(place)?, nth(index)?)
    }

    /// The tab whose title editor is open.
    fn editing_tab(&self) -> Option<TabId> {
        let shown = self.shown.borrow();
        let mut tabs = shown.as_ref()?.panes.iter().flat_map(|p| &p.tabs);
        tabs.find(|t| t.editing).map(|t| t.id)
    }

    /// Answers at once whether the app takes the key; the message itself may only queue.
    fn key(&self, zone: ui::FocusZone, place: i32, text: &str, mods: Mods) -> bool {
        let chord = Chord {
            vk: Vk(self.virtual_key.take().unwrap_or(0)),
            mods,
        };
        let pane = nth(place)
            .and_then(|p| self.pane_at(p))
            .map(|(pane, _)| pane);
        let (zone, in_pane, in_text) = match zone {
            ui::FocusZone::List => (Zone::List, pane, false),
            ui::FocusZone::Address => (Zone::Address, pane, true),
            ui::FocusZone::Search => (Zone::Search, pane, true),
            ui::FocusZone::Rename => (Zone::RenameEditor, pane, true),
            ui::FocusZone::TabTitle => (Zone::TabTitleEditor, None, true),
            ui::FocusZone::Favorite => (Zone::FavoriteEditor, None, true),
            ui::FocusZone::Tree => (Zone::Tree, None, false),
            ui::FocusZone::Settings => (Zone::Settings, None, false),
            ui::FocusZone::SettingsText => (Zone::Settings, None, true),
            ui::FocusZone::Other => (Zone::Window, None, false),
        };
        if in_text && text_input_keeps(chord) {
            return false;
        }
        let text = typed(text, mods);
        if !command::handles(zone, in_pane.is_some(), chord, text) {
            return false;
        }
        // A key names a pane at most, and the title being edited may be any tab's.
        let routed = command::route(zone, in_pane.is_some(), chord);
        if zone == Zone::TabTitleEditor && routed == Some(Command::CancelTitleEdit) {
            if let Some(tab) = self.editing_tab() {
                self.command(Command::CancelTitleEdit, Target::Tab(tab));
            }
            return true;
        }
        self.send(Msg::Input(Input::Key {
            zone,
            in_pane,
            chord,
            text,
        }));
        true
    }

    fn tool(&self, place: i32, index: i32, at: (f32, f32)) {
        let found = nth(place).zip(nth(index));
        let item = found.and_then(|(place, index)| self.tool_at(place, index));
        let Some((ToolItemView::Button { button, .. }, pane)) = item else {
            return;
        };
        let target = Target::Pane(pane);
        match button.action {
            ButtonAction::Run(cmd) => self.command(cmd, target),
            ButtonAction::Open(menu) => self.input(Some(Input::OpenMenu {
                menu,
                target,
                at: self.screen_point(at),
            })),
        }
    }

    fn tool_at(
        &self,
        place: usize,
        index: usize,
    ) -> Option<(ToolItemView, flexdir_core::state::PaneId)> {
        let (pane, _) = self.pane_at(place)?;
        Some((self.tool_item(place, index)?, pane))
    }

    /// The widths a place has for its tools and tabs, when they are not the ones the core
    /// was last told.
    fn tell_widths(&self, place: i32) {
        if let Some(place) = nth(place).filter(|&p| p < super::PLACES) {
            for msg in self.changed_widths(place) {
                self.send(msg);
            }
        }
    }

    fn pointer(&self, place: i32, event: ItemPointer) {
        let ItemPointer {
            kind,
            button,
            at,
            mods,
            left_down,
            focus,
        } = event;
        let Some(place) = nth(place) else {
            return;
        };
        let Some((pane, tab)) = self.pane_at(place) else {
            return;
        };
        self.pointer_at.set((place, (at.x, at.y)));
        let button = nth(button).and_then(|i| BUTTONS.get(i).copied().flatten());
        let ev = match (kind, button) {
            (DOWN, Some(Button::Back | Button::Forward)) => {
                return self.send(Msg::Input(Input::NavButton {
                    pane: Some(pane),
                    forward: button == Some(Button::Forward),
                }));
            }
            (DOWN, Some(button)) => PointerEv::Down {
                at,
                button,
                mods,
                list_had_focus: focus,
            },
            (UP, Some(button)) => {
                let ((left, top), _) = self.item_view(place);
                PointerEv::Up {
                    at,
                    button,
                    mods,
                    screen: self.screen_point((left + at.x, top + at.y)),
                }
            }
            (MOVE, _) => PointerEv::Move {
                at,
                left_down,
                mods,
            },
            (DOWN | UP, None) => return,
            _ => PointerEv::CaptureLost,
        };
        self.send(Msg::Input(Input::Pointer { tab, ev }));
    }

    /// The mouse on a tab: a left press may become a drag, the middle button closes, the
    /// right button's release opens the tab menu.
    fn tab_pointer(&self, place: i32, index: i32, kind: i32, button: i32, at: (f32, f32)) {
        let button = nth(button).and_then(|i| BUTTONS.get(i).copied().flatten());
        let tab = self.strip_tab(place, index);
        match (kind, button, tab) {
            (DOWN, Some(Button::Left), Some(_)) => {
                if let (Some(place), Some(index)) = (nth(place), nth(index)) {
                    self.tab_pressed(place, index, at);
                }
            }
            (DOWN, Some(Button::Middle), Some(tab)) => {
                self.command(Command::CloseTab, Target::Tab(tab));
            }
            (UP, Some(Button::Left), _) => {
                if let Some(msg) = self.tab_released() {
                    self.send(msg);
                }
            }
            (UP, Some(Button::Right), Some(tab)) => self.input(Some(Input::OpenMenu {
                menu: MenuId::Tab,
                target: Target::Tab(tab),
                at: self.screen_point(at),
            })),
            (MOVE, _, _) => self.tab_moved(at),
            (DOWN | UP, _, _) => {}
            _ => self.tab_drag_cancelled(),
        }
    }

    fn measure(&self, text: &str) -> f32 {
        self.ui.set_ruler_text(text.into());
        self.ui.get_ruler_width()
    }

    /// A double click on a column edge: the widths the header and the cells on screen would
    /// like, for the core to fit the column to.
    fn column_autofit(&self, place: i32, column: i32) {
        let (Some(place), Some(column)) = (nth(place), nth(column)) else {
            return;
        };
        let Some(&key) = COLUMNS.get(column) else {
            return;
        };
        let (pane, sorted, texts) = {
            let shown = self.shown.borrow();
            let Some(pane) = shown.as_ref().and_then(|v| v.panes.get(place)) else {
                return;
            };
            let entries = pane.area.cells.iter().filter(|c| c.kind == CellKind::Entry);
            let texts: Vec<String> = entries
                .map(|c| match key {
                    SortKey::Name => c.name.clone(),
                    SortKey::Size => c.size.clone(),
                    SortKey::Type => c.type_name.clone(),
                    SortKey::Modified => c.modified.clone(),
                })
                .collect();
            let sorted = pane.sort_indicator.map(|(at, _)| usize::from(at)) == Some(column);
            (pane.id, sorted, texts)
        };
        let room = if key == SortKey::Name {
            NAME_CELL_ROOM
        } else {
            CELL_ROOM
        };
        let arrow = if sorted { SORT_ARROW_ROOM } else { 0.0 };
        let header = self.measure(command::spec(Command::SortBy(key)).label) + CELL_ROOM + arrow;
        let mut measured = vec![header];
        measured.extend(texts.iter().map(|text| self.measure(text) + room));
        self.input(Some(Input::ColumnAutofit {
            pane,
            column: column as u8,
            measured,
        }));
    }

    fn setting_row(&self, row: i32) -> Option<SettingRowView> {
        let shown = self.shown.borrow();
        let panel = shown.as_ref()?.settings.as_ref()?;
        panel.rows.get(nth(row)?).cloned()
    }

    /// A radio button or a row of a list was picked: its JSON name goes to the core.
    fn setting_pick(&self, row: i32, choice: i32) {
        let choice = nth(choice);
        let picked = match self.setting_row(row) {
            Some(SettingRowView::Radio { key, options, .. }) => choice
                .and_then(|i| options.get(i).copied())
                .map(|(json, _, _)| (key, json)),
            Some(SettingRowView::Combo { key, .. }) => {
                let choices = settings::setting(key).and_then(|spec| match &spec.widget {
                    Widget::Combo(choices) => Some(choices()),
                    _ => None,
                });
                choice
                    .zip(choices)
                    .and_then(|(i, choices)| choices.get(i).copied())
                    .map(|(json, _)| (key, json))
            }
            _ => None,
        };
        self.input(picked.map(|(key, value)| Input::SettingPick { key, value }));
    }

    /// The OS window minimizes, maximizes and closes itself. A screen with no OS window
    /// behind it can only be closed.
    fn caption(&self, which: i32) {
        let host = self.captions.borrow().clone();
        match host {
            Some(host) => host(which),
            None if which == CLOSE => self.command(Command::CloseWindow, Target::Active),
            None => {}
        }
    }

    fn activity(&self, which: i32) {
        if which == SETTINGS {
            return self.command(Command::OpenSettings, Target::Active);
        }
        let action = {
            let shown = self.shown.borrow();
            let button = shown
                .as_ref()
                .and_then(|v| nth(which).and_then(|i| v.activity.get(i)));
            button.map(|b| b.action)
        };
        if let Some(ButtonAction::Run(cmd)) = action {
            self.command(cmd, Target::Active);
        }
    }
}

/// Wires one callback of the screen to a method of the bridge.
macro_rules! on {
    ($wire:ident, $bridge:ident, $setter:ident, |$b:ident $(, $arg:ident)*| $body:expr) => {{
        let weak = Rc::downgrade($bridge);
        $wire.$setter(move |$($arg),*| {
            if let Some($b) = weak.upgrade() {
                $body
            }
        });
    }};
}

pub fn connect(bridge: &Rc<Bridge>, dispatch: impl Fn(Msg) + 'static) {
    let ui = &bridge.ui;
    let dispatch: Rc<dyn Fn(Msg)> = Rc::new(dispatch);
    *bridge.dispatch.borrow_mut() = Some(dispatch);
    let wire = ui.global::<ui::Wire>();

    let weak = Rc::downgrade(bridge);
    wire.on_key(move |zone, place, text, ctrl, alt, shift| {
        let mods = Mods { ctrl, shift, alt };
        weak.upgrade()
            .is_some_and(|b| b.key(zone, place, text.as_str(), mods))
    });

    // The window's own chrome. Closing hides: the app stays resident (spec 06 §6).
    on!(wire, bridge, on_caption, |b, which| b.caption(which));
    on!(wire, bridge, on_pin_current, |b| b
        .command(Command::PinCurrentFolder, Target::Active));
    on!(wire, bridge, on_set_split, |b, panes| {
        if let Ok(panes) = u8::try_from(panes) {
            b.command(Command::SetSplit(panes), Target::Active);
        }
    });
    on!(wire, bridge, on_activity, |b, which| b.activity(which));
    on!(wire, bridge, on_notice, |b, which| {
        if let Some(&cmd) = nth(which).and_then(|i| NOTICES.get(i)) {
            b.command(cmd, Target::Active);
        }
    });

    // Toolbar and tab strip.
    on!(wire, bridge, on_tool, |b, place, index, x, y| b.tool(
        place,
        index,
        (x, y)
    ));
    on!(wire, bridge, on_toolbar_width, |b, place, _width| b
        .tell_widths(place));
    on!(wire, bridge, on_tab_strip_width, |b, place, _width| b
        .tell_widths(place));
    on!(
        wire,
        bridge,
        on_tab_pointer,
        |b, place, index, kind, button, x, y| b.tab_pointer(place, index, kind, button, (x, y))
    );
    on!(wire, bridge, on_tab_invoke, |b, place, index| {
        if let Some(tab) = b.strip_tab(place, index) {
            b.command(Command::ActivateTab, Target::Tab(tab));
        }
    });
    on!(wire, bridge, on_tab_close, |b, place, index| {
        if let Some(tab) = b.strip_tab(place, index) {
            b.command(Command::CloseTab, Target::Tab(tab));
        }
    });
    on!(wire, bridge, on_new_tab, |b, place| b
        .pane_command(place, Command::NewTab));
    on!(wire, bridge, on_tab_wheel, |b, place, delta| {
        let pane = nth(place).and_then(|p| b.pane_at(p)).map(|(pane, _)| pane);
        let delta = (delta / SLINT_NOTCH * WHEEL_DELTA).round() as i32;
        b.input(pane.map(|pane| Input::TabStripWheel { pane, delta }));
    });
    on!(
        wire,
        bridge,
        on_tab_title_commit,
        |b, place, index, text| {
            let tab = b.strip_tab(place, index);
            let text = text.into();
            b.input(tab.map(|tab| Input::TitleCommit { tab, text }));
        }
    );
    on!(wire, bridge, on_tab_title_lost, |b, place, index| {
        if let Some(tab) = b.strip_tab(place, index) {
            b.command(Command::CancelTitleEdit, Target::Tab(tab));
        }
    });

    // Address row.
    on!(wire, bridge, on_address_edited, |b, place, text| {
        let tab = b.active_tab_at(place);
        let text = text.into();
        b.input(tab.map(|tab| Input::AddressEdit { tab, text }));
    });
    on!(wire, bridge, on_address_accepted, |b, place, text| {
        let tab = b.active_tab_at(place);
        let text = text.into();
        b.input(tab.map(|tab| Input::AddressSubmit { tab, text }));
    });
    on!(wire, bridge, on_address_blank_clicked, |b, place| b
        .pane_command(place, Command::EditAddress));
    on!(wire, bridge, on_address_blurred, |b, place| {
        let tab = b.active_tab_at(place);
        b.input(tab.map(|tab| Input::AddressBlur { tab }));
    });
    // Search box.
    on!(wire, bridge, on_search_clicked, |b, place| b
        .pane_command(place, Command::FocusSearch));
    on!(wire, bridge, on_search_blurred, |b, place| {
        let tab = b.active_tab_at(place);
        b.input(tab.map(|tab| Input::SearchBlur { tab }));
    });
    on!(wire, bridge, on_search_edited, |b, place, text| {
        let tab = b.active_tab_at(place);
        let text = text.into();
        b.input(tab.map(|tab| Input::SearchEdit { tab, text }));
    });
    on!(wire, bridge, on_search_accepted, |b, place| {
        let tab = b.active_tab_at(place);
        b.input(tab.map(|tab| Input::SearchSubmit { tab }));
    });
    on!(wire, bridge, on_search_regex, |b, place, on| {
        let tab = b.active_tab_at(place);
        b.input(tab.map(|tab| Input::SearchRegex { tab, on }));
    });
    on!(wire, bridge, on_crumb_clicked, |b, place, index| {
        let path = nth(place)
            .zip(nth(index))
            .and_then(|(place, index)| b.crumb_path(place, index));
        let tab = b.active_tab_at(place);
        b.input(
            tab.zip(path)
                .map(|(tab, text)| Input::AddressSubmit { tab, text }),
        );
    });

    on!(wire, bridge, on_crumb_menu, |b, place, x, y| {
        let pane = nth(place).and_then(|p| b.pane_at(p)).map(|(pane, _)| pane);
        let at = b.screen_point((x, y));
        b.input(pane.map(|pane| Input::OpenMenu {
            menu: MenuId::Crumbs,
            target: Target::Pane(pane),
            at,
        }));
    });

    // Column headers.
    on!(wire, bridge, on_sort, |b, place, column| {
        if nth(column) == Some(usize::from(LOCATION_COLUMN)) {
            b.pane_command(place, Command::SortByLocation);
        } else if let Some(&key) = nth(column).and_then(|i| COLUMNS.get(i)) {
            b.pane_command(place, Command::SortBy(key));
        }
    });
    on!(wire, bridge, on_header_menu, |b, place, x, y| {
        let pane = nth(place).and_then(|p| b.pane_at(p)).map(|(pane, _)| pane);
        let at = b.screen_point((x, y));
        b.input(pane.map(|pane| Input::OpenMenu {
            menu: MenuId::GroupBy,
            target: Target::Pane(pane),
            at,
        }));
    });
    on!(
        wire,
        bridge,
        on_column_drag,
        |b, place, column, start_width, start_x, x| {
            let pane = nth(place).and_then(|p| b.pane_at(p)).map(|(pane, _)| pane);
            let column = u8::try_from(column).ok();
            let width = layout::column_drag_width(start_width, start_x, x);
            b.input(pane.zip(column).map(|(pane, column)| Input::ColumnDrag {
                pane,
                column,
                width,
            }));
        }
    );
    on!(wire, bridge, on_column_autofit, |b, place, column| b
        .column_autofit(place, column));

    // Item area.
    on!(
        wire,
        bridge,
        on_viewport,
        |b, place, x, y, width, height| {
            let Some(place) = nth(place).filter(|&p| p < super::PLACES) else {
                return;
            };
            let viewport = Viewport {
                size: (width, height),
                offset: (x, y),
            };
            if let Some((_, tab)) = b.pane_at(place) {
                b.places[place].reported.set((x, y));
                b.input(Some(Input::Viewport { tab, viewport }));
            }
        }
    );
    on!(
        wire,
        bridge,
        on_pointer,
        |b, place, kind, button, x, y, ctrl, shift, alt, left_down, had_focus| {
            let event = ItemPointer {
                kind,
                button,
                at: Point { x, y },
                mods: Mods { ctrl, shift, alt },
                left_down,
                focus: had_focus,
            };
            b.pointer(place, event)
        }
    );
    on!(wire, bridge, on_rename_commit, |b, place, text| {
        let tab = b.active_tab_at(place);
        let text = text.into();
        b.input(tab.map(|tab| Input::RenameCommit { tab, text }));
    });
    on!(wire, bridge, on_rename_lost, |b, place| {
        let tab = b.active_tab_at(place);
        b.input(tab.map(|tab| Input::RenameFocusLost { tab }));
    });

    // Splitters.
    on!(
        wire,
        bridge,
        on_splitter_drag_end,
        |b, axis, before, after| {
            let axis = if axis == 0 { Axis::Columns } else { Axis::Rows };
            b.input(Some(Input::SplitterDragEnd {
                axis,
                before,
                after,
            }));
        }
    );
    on!(wire, bridge, on_tree_width, |b, width| b
        .input(Some(Input::TreeWidth(width))));

    // Side panel.
    on!(wire, bridge, on_tree_select, |b, panel, index| {
        let node = nth(index).and_then(|i| b.node_at(panel, i));
        b.input(node.map(|(node, _)| Input::TreeSelect(node)));
    });
    on!(wire, bridge, on_tree_expand, |b, panel, index| {
        let node = nth(index).and_then(|i| b.node_at(panel, i));
        b.input(node.map(|(node, open)| Input::TreeExpand {
            node,
            expanded: !open,
        }));
    });
    on!(wire, bridge, on_tree_menu, |b, panel, index, x, y| {
        let node = nth(index).and_then(|i| b.node_at(panel, i));
        let at = b.screen_point((x, y));
        b.input(node.map(|(node, _)| Input::OpenMenu {
            menu: MenuId::TreeNode,
            target: Target::Node(node),
            at,
        }));
    });
    on!(
        wire,
        bridge,
        on_tree_label_commit,
        |b, panel, index, text| {
            let node = nth(index).and_then(|i| b.node_at(panel, i));
            let text = text.into();
            b.input(node.map(|(node, _)| Input::FavLabelCommit { node, text }));
        }
    );
    on!(wire, bridge, on_tree_label_lost, |b, panel, index| {
        if let Some((node, _)) = nth(index).and_then(|i| b.node_at(panel, i)) {
            b.command(Command::FavCancelRename, Target::Node(node));
        }
    });
    on!(wire, bridge, on_collapse_tree, |b| b
        .command(Command::CollapseTree, Target::Active));

    // Settings panel.
    on!(wire, bridge, on_setting_check, |b, row, checked| {
        if let Some(SettingRowView::Check { key, .. }) = b.setting_row(row) {
            b.input(Some(Input::SettingCheck { key, checked }));
        }
    });
    on!(wire, bridge, on_setting_pick, |b, row, choice| b
        .setting_pick(row, choice));
    on!(wire, bridge, on_setting_text, |b, named, text| {
        let key = settings::setting(named.as_str()).map(|spec| spec.json_key);
        let text = text.into();
        b.input(key.map(|key| Input::SettingText { key, text }));
    });
    on!(wire, bridge, on_setting_button, |b, row| {
        if let Some(SettingRowView::Button { cmd, .. }) = b.setting_row(row) {
            b.command(cmd, Target::Active);
        }
    });
    on!(wire, bridge, on_close_settings, |b| b
        .command(Command::CloseSettings, Target::Active));

    let weak = Rc::downgrade(bridge);
    ui.window().on_close_requested(move || {
        if let Some(bridge) = weak.upgrade() {
            bridge.send(Msg::Life(Life::CloseRequested));
        }
        CloseRequestResponse::KeepWindowShown
    });
}
