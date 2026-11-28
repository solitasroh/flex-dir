//! Per-pane back/forward history, browser style. Spec 03 §2.2.
use crate::location::Location;

/// `index` points into `items`; an empty `items` means nothing visited yet.
#[derive(Clone, Debug, Default)]
pub struct History {
    items: Vec<Location>,
    index: usize,
}

impl History {
    pub const MAX: usize = 100;

    pub fn current(&self) -> Option<&Location> {
        self.items.get(self.index)
    }

    pub fn can_go_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.items.len()
    }

    /// Going to the current location again keeps the forward entries (refresh, reselecting).
    pub fn navigate(&mut self, to: Location) {
        if self.current() == Some(&to) {
            return;
        }
        self.items.truncate(self.index + 1);
        self.items.push(to);
        if self.items.len() > Self::MAX {
            self.items.drain(..self.items.len() - Self::MAX);
        }
        self.index = self.items.len() - 1;
    }

    /// `None` leaves the state alone: enablement and execution can race.
    pub fn back(&mut self) -> Option<&Location> {
        if !self.can_go_back() {
            return None;
        }
        self.index -= 1;
        self.current()
    }

    pub fn forward(&mut self) -> Option<&Location> {
        if !self.can_go_forward() {
            return None;
        }
        self.index += 1;
        self.current()
    }
}
