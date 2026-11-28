//! Slint callbacks -> `Msg`. A callback says "the n-th of what is shown"; the bridge resolves
//! it against the projection on screen and forwards. What the message means is the core's.
use std::rc::{Rc, Weak};

use flexdir_core::command::{self, Chord, Command, Mods, Vk, Zone};
use flexdir_core::msg::{Button, Input, Msg, PointerEv, Target};
use flexdir_core::sort::SortKey;
use flexdir_core::view::{ButtonAction, ToolItemView};
use flexdir_core::viewmode::{Point, Viewport};
use slint::{CloseRequestResponse, ComponentHandle};

use super::Bridge;
use crate::{pending, ui};

/// The Details columns, in the order `pane.slint` numbers them.
const COLUMNS: [SortKey; 4] = [
    SortKey::Name,
    SortKey::Size,
    SortKey::Type,
    SortKey::Modified,
];

/// Caption buttons, in the order `titlebar.slint` numbers them.
const MINIMIZE: i32 = 0;
const MAXIMIZE: i32 = 1;

/// Pointer event kinds, in the order `item-area.slint` numbers them.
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

struct Wires<D> {
    bridge: Weak<Bridge>,
    dispatch: D,
}

impl<D: Fn(Msg)> Wires<D> {
    fn input(&self, make: impl FnOnce(&Bridge) -> Option<Input>) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        if let Some(input) = make(&bridge) {
            (self.dispatch)(Msg::Input(input));
        }
    }

    fn command(&self, cmd: Command) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        if let Some((pane, _)) = bridge.active() {
            (self.dispatch)(Msg::Command {
                cmd,
                target: Target::Pane(pane),
            });
        }
    }

    /// Answers at once whether the app takes the key; the message itself may only queue.
    fn key(&self, zone: ui::FocusZone, text: &str, mods: Mods) -> bool {
        let Some(bridge) = self.bridge.upgrade() else {
            return false;
        };
        let chord = Chord {
            vk: Vk(bridge.virtual_key.take().unwrap_or(0)),
            mods,
        };
        let pane = bridge.active().map(|(pane, _)| pane);
        let (zone, in_pane) = match zone {
            ui::FocusZone::List => (Zone::List, pane),
            ui::FocusZone::Address => (Zone::Address, pane),
            ui::FocusZone::Rename => (Zone::RenameEditor, pane),
            ui::FocusZone::Other => (Zone::Window, None),
        };
        let in_text = matches!(zone, Zone::Address | Zone::RenameEditor);
        if in_text && text_input_keeps(chord) {
            return false;
        }
        let text = typed(text, mods);
        if !command::handles(zone, in_pane.is_some(), chord, text) {
            return false;
        }
        let routed = command::route(zone, in_pane.is_some(), chord);
        if routed.is_none_or(pending::core_runs) {
            (self.dispatch)(Msg::Input(Input::Key {
                zone,
                in_pane,
                chord,
                text,
            }));
        }
        true
    }

    fn tool(&self, index: i32, at: (f32, f32)) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        let item = usize::try_from(index).ok().and_then(|i| bridge.tool(i));
        let (Some(ToolItemView::Button { button, .. }), Some((pane, _))) = (item, bridge.active())
        else {
            return;
        };
        let target = Target::Pane(pane);
        match button.action {
            ButtonAction::Run(cmd) if pending::core_runs(cmd) => {
                (self.dispatch)(Msg::Command { cmd, target })
            }
            ButtonAction::Run(_) => {}
            ButtonAction::Open(menu) => (self.dispatch)(Msg::Input(Input::OpenMenu {
                menu,
                target,
                at: bridge.screen_point(at),
            })),
        }
    }

    /// The tab row's width for tools, plus what the core counts for the items this screen
    /// draws in the navigation row instead.
    fn toolbar_width(&self, for_tools: f32) {
        self.input(|b| {
            let (pane, _) = b.active()?;
            Some(Input::ToolbarWidth {
                pane,
                width: for_tools + super::sync::nav_row_width(),
            })
        });
    }

    fn pointer(&self, kind: i32, button: i32, at: Point, mods: Mods, left_down: bool, focus: bool) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        let Some((pane, tab)) = bridge.active() else {
            return;
        };
        bridge.pointer_at.set((at.x, at.y));
        let button = usize::try_from(button)
            .ok()
            .and_then(|i| BUTTONS.get(i).copied().flatten());
        let ev = match (kind, button) {
            (DOWN, Some(Button::Back | Button::Forward)) => {
                return (self.dispatch)(Msg::Input(Input::NavButton {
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
                let ((left, top), _) = bridge.item_view();
                PointerEv::Up {
                    at,
                    button,
                    mods,
                    screen: bridge.screen_point((left + at.x, top + at.y)),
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
        (self.dispatch)(Msg::Input(Input::Pointer { tab, ev }));
    }
}

pub fn connect(bridge: &Rc<Bridge>, dispatch: impl Fn(Msg) + 'static) {
    let ui = &bridge.ui;
    let dispatch = Rc::new(dispatch);
    let also: Rc<dyn Fn(Msg)> = dispatch.clone();
    *bridge.dispatch.borrow_mut() = Some(also);
    let wires = Rc::new(Wires {
        bridge: Rc::downgrade(bridge),
        dispatch: move |msg| dispatch(msg),
    });

    let w = wires.clone();
    ui.on_key(move |zone, text, ctrl, alt, shift| {
        w.key(zone, text.as_str(), Mods { ctrl, shift, alt })
    });
    let w = wires.clone();
    ui.on_tool(move |index, x, y| w.tool(index, (x, y)));
    let w = wires.clone();
    ui.on_toolbar_width(move |width| w.toolbar_width(width));
    let w = wires.clone();
    ui.on_address_edited(move |text| {
        w.input(|b| {
            let (_, tab) = b.active()?;
            let text = text.into();
            Some(Input::AddressEdit { tab, text })
        })
    });
    let w = wires.clone();
    ui.on_address_accepted(move |text| {
        w.input(|b| {
            let (_, tab) = b.active()?;
            let text = text.into();
            Some(Input::AddressSubmit { tab, text })
        })
    });
    let w = wires.clone();
    ui.on_address_blank_clicked(move || w.command(Command::EditAddress));
    let w = wires.clone();
    ui.on_address_blurred(move || {
        w.input(|b| {
            let (_, tab) = b.active()?;
            Some(Input::AddressBlur { tab })
        })
    });
    let w = wires.clone();
    ui.on_crumb_clicked(move |index| {
        w.input(|b| {
            let (_, tab) = b.active()?;
            let text = b.crumb_path(usize::try_from(index).ok()?)?;
            Some(Input::AddressSubmit { tab, text })
        })
    });
    let w = wires.clone();
    ui.on_sort(move |column| {
        let key = usize::try_from(column).ok().and_then(|i| COLUMNS.get(i));
        if let Some(&key) = key {
            w.command(Command::SortBy(key));
        }
    });
    let w = wires.clone();
    ui.on_viewport(move |x, y, width, height| {
        w.input(|b| {
            b.reported.set((x, y));
            let (_, tab) = b.active()?;
            let viewport = Viewport {
                size: (width, height),
                offset: (x, y),
            };
            Some(Input::Viewport { tab, viewport })
        })
    });
    let w = wires.clone();
    ui.on_pointer(
        move |kind, button, x, y, ctrl, shift, alt, left_down, had_focus| {
            let mods = Mods { ctrl, shift, alt };
            w.pointer(kind, button, Point { x, y }, mods, left_down, had_focus)
        },
    );
    let w = wires.clone();
    ui.on_rename_commit(move |text| {
        w.input(|b| {
            let (_, tab) = b.active()?;
            let text = text.into();
            Some(Input::RenameCommit { tab, text })
        })
    });
    let w = wires;
    ui.on_rename_lost(move || {
        w.input(|b| {
            let (_, tab) = b.active()?;
            Some(Input::RenameFocusLost { tab })
        })
    });

    // The window's own chrome. Closing hides: the app stays resident (spec 06 §6).
    let weak = ui.as_weak();
    ui.on_title_drag(move || {
        if let Some(ui) = weak.upgrade() {
            crate::window::begin_move(ui.window());
        }
    });
    let weak = ui.as_weak();
    ui.on_caption(move |which| {
        let Some(ui) = weak.upgrade() else { return };
        let window = ui.window();
        match which {
            MINIMIZE => window.set_minimized(true),
            MAXIMIZE => window.set_maximized(!window.is_maximized()),
            _ => super::report(ui.hide()),
        }
    });
    ui.window()
        .on_close_requested(|| CloseRequestResponse::HideWindow);
}
