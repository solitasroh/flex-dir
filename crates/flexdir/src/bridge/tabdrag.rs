//! A tab pressed and carried along the tab rows (spec 05 탭 끌기). The pointer is followed
//! inside the window; no OS drag loop runs. Where the tab would land is the core's
//! arithmetic (`tabstrip`); the drop itself is `Input::TabDrop`.
use flexdir_core::command::Command;
use flexdir_core::msg::{Input, Msg, Target};
use flexdir_core::state::TabId;
use flexdir_core::tabstrip::{self, Strip};

use super::{inside, Bridge, PLACES};

pub(super) struct TabDrag {
    pub(super) tab: TabId,
    /// The place of the strip the tab was pressed on, and the tab's place in it.
    pub(super) from: usize,
    pub(super) index: usize,
    start: (f32, f32),
    /// The pointer went past the drag distance: the press is no click any more.
    pub(super) dragging: bool,
    pub(super) over: Option<Over>,
}

/// The strip under the pointer while a tab is dragged.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Over {
    pub(super) place: usize,
    /// On the tab's own strip: the gap it would move to and where the insertion line stands.
    /// Another pane's strip takes the tab as a whole.
    pub(super) gap: Option<(usize, f32)>,
}

impl Bridge {
    pub(super) fn tab_pressed(&self, place: usize, index: usize, at: (f32, f32)) {
        let Some(tab) = self.tab_at(place, index) else {
            return;
        };
        *self.tab_drag.borrow_mut() = Some(TabDrag {
            tab,
            from: place,
            index,
            start: at,
            dragging: false,
            over: None,
        });
    }

    pub(super) fn tab_moved(&self, at: (f32, f32)) {
        let Some((from, start, dragging)) = self
            .tab_drag
            .borrow()
            .as_ref()
            .map(|d| (d.from, d.start, d.dragging))
        else {
            return;
        };
        let (dx, dy) = self.drag_threshold.get();
        let past = (at.0 - start.0).abs() > dx || (at.1 - start.1).abs() > dy;
        if !dragging && !past {
            return;
        }
        let over = self.strip_under(at, from);
        if let Some(drag) = self.tab_drag.borrow_mut().as_mut() {
            drag.dragging = true;
            drag.over = over;
        }
        self.show_drag();
    }

    /// The button came up: a drop for a tab that was dragged, a click for one that was not.
    pub(super) fn tab_released(&self) -> Option<Msg> {
        let drag = self.tab_drag.borrow_mut().take()?;
        self.show_drag();
        if !drag.dragging {
            return Some(Msg::Command {
                cmd: Command::ActivateTab,
                target: Target::Tab(drag.tab),
            });
        }
        let over = drag.over?;
        let (onto, _) = self.pane_at(over.place)?;
        Some(Msg::Input(Input::TabDrop {
            tab: drag.tab,
            onto,
            gap: over.gap.map(|(gap, _)| gap),
        }))
    }

    pub(super) fn tab_drag_cancelled(&self) {
        if self.tab_drag.borrow_mut().take().is_some() {
            self.show_drag();
        }
    }

    fn show_drag(&self) {
        for place in 0..PLACES {
            self.show_scalars(place);
        }
    }

    /// The tab row a point of the window is over. On the row the tab came from, the gap is
    /// counted from the tabs as they stand on screen, scroll included.
    fn strip_under(&self, at: (f32, f32), from: usize) -> Option<Over> {
        let shown = self.shown.borrow();
        let panes = &shown.as_ref()?.panes;
        let place = (0..panes.len()).find(|&place| {
            let (origin, size) = self.tab_row(place);
            inside(at, origin, size)
        })?;
        if place != from {
            return Some(Over { place, gap: None });
        }
        let chips = &panes[place].tabs;
        let strip = Strip::new(chips.iter().map(|c| c.width).collect());
        // The first tab's left edge on screen is the strip's start less its scroll offset.
        let offset = chips.first().map_or(0.0, |c| -c.x);
        let ((left, _), _) = self.tab_row(place);
        let gap = tabstrip::gap_at(&strip, offset, at.0 - left);
        let line = tabstrip::insertion_x(&strip, offset, gap);
        Some(Over {
            place,
            gap: Some((gap, line)),
        })
    }
}
