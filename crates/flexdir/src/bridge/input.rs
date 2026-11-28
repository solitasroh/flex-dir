//! Slint callbacks -> `Msg`. A callback says "the n-th of what is shown"; the bridge resolves
//! it against the projection on screen and forwards. What the message means is the core's.
use std::rc::{Rc, Weak};

use flexdir_core::command::Command;
use flexdir_core::msg::{Input, Msg, Target};
use flexdir_core::viewmode::Viewport;
use slint::{CloseRequestResponse, ComponentHandle};

use super::Bridge;

/// The navigation row's buttons, in the order `pane.slint` numbers them.
const NAV: [Command; 4] = [
    Command::GoBack,
    Command::GoForward,
    Command::GoUp,
    Command::Refresh,
];

/// Caption buttons, in the order `titlebar.slint` numbers them.
const MINIMIZE: i32 = 0;
const MAXIMIZE: i32 = 1;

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

    fn address_edited(&self, text: String) {
        self.input(|b| {
            let (_, tab) = b.active()?;
            Some(Input::AddressEdit { tab, text })
        });
    }

    fn address_accepted(&self, text: String) {
        self.input(|b| {
            let (_, tab) = b.active()?;
            Some(Input::AddressSubmit { tab, text })
        });
    }

    fn crumb_clicked(&self, index: i32) {
        self.input(|b| {
            let (_, tab) = b.active()?;
            let text = b.crumb_path(usize::try_from(index).ok()?)?;
            Some(Input::AddressSubmit { tab, text })
        });
    }

    fn nav(&self, which: i32) {
        let Some(bridge) = self.bridge.upgrade() else {
            return;
        };
        let cmd = usize::try_from(which).ok().and_then(|i| NAV.get(i));
        if let (Some(&cmd), Some((pane, _))) = (cmd, bridge.active()) {
            (self.dispatch)(Msg::Command {
                cmd,
                target: Target::Pane(pane),
            });
        }
    }

    fn viewport(&self, viewport: Viewport) {
        self.input(|b| {
            let (_, tab) = b.active()?;
            Some(Input::Viewport { tab, viewport })
        });
    }
}

pub fn connect(bridge: &Rc<Bridge>, dispatch: impl Fn(Msg) + 'static) {
    let ui = &bridge.ui;
    let wires = Rc::new(Wires {
        bridge: Rc::downgrade(bridge),
        dispatch,
    });

    let w = wires.clone();
    ui.on_address_edited(move |text| w.address_edited(text.into()));
    let w = wires.clone();
    ui.on_address_accepted(move |text| w.address_accepted(text.into()));
    let w = wires.clone();
    ui.on_crumb_clicked(move |index| w.crumb_clicked(index));
    let w = wires.clone();
    ui.on_nav(move |which| w.nav(which));
    let w = wires;
    ui.on_viewport(move |x, y, width, height| {
        w.viewport(Viewport {
            size: (width, height),
            offset: (x, y),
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
