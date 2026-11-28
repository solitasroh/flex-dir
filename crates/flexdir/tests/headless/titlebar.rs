//! What the title bar tells the OS window: where its pressable parts are, and which caption
//! button was pressed.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir::ui::Area;
use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, Model};

use crate::screen::{screen, tick, Screen};

fn bounds(e: &ElementHandle) -> (f32, f32, f32, f32) {
    let (at, size) = (e.absolute_position(), e.size());
    (at.x, at.y, size.width, size.height)
}

fn quad(a: &Area) -> (f32, f32, f32, f32) {
    (a.x, a.y, a.w, a.h)
}

fn told(s: &Screen) -> Vec<(f32, f32, f32, f32)> {
    s.ui.get_title_controls().iter().map(|a| quad(&a)).collect()
}

#[test]
fn the_title_bar_tells_where_its_pressable_parts_are() {
    let s = screen();
    for width in [1000.0, 1440.0] {
        s.resize(width, 600.0);
        let drawn = [
            "pin-current",
            "split-presets",
            "caption-minimize",
            "caption-close",
        ];
        let drawn: Vec<_> = drawn.iter().map(|id| bounds(&s.by_id(id))).collect();
        assert_eq!(told(&s), drawn, "at {width}");
        assert_eq!(
            quad(&s.ui.get_max_button()),
            bounds(&s.by_id("caption-maximize")),
            "at {width}"
        );
        // The four presets lie inside the part told for their group.
        let (x, y, w, h) = drawn[1];
        for preset in s.all("split-preset") {
            let (px, py, pw, ph) = bounds(&preset);
            assert!(px >= x && py >= y && px + pw <= x + w && py + ph <= y + h);
        }
    }
}

#[test]
fn a_caption_button_goes_to_the_window_behind_the_screen() {
    let s = screen();
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let sink = pressed.clone();
    s.rt.bridge()
        .set_caption_host(move |which| sink.borrow_mut().push(which));
    for id in ["caption-minimize", "caption-maximize", "caption-close"] {
        s.click(id);
    }
    tick();
    assert_eq!(*pressed.borrow(), [0, 1, 2]);
    assert!(
        s.ui.window().is_visible(),
        "with a window behind it the screen does not close itself"
    );
}
