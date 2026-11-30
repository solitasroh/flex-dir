//! Per-pane back/forward history, browser style. Spec 03 §2.2.
use crate::location::Location;

/// `index` points into `items`; an empty `items` means nothing visited yet. A tab's history
/// holds `Visit`s; the default `Location` is what a plain folder history holds.
#[derive(Clone, Debug)]
pub struct History<T = Location> {
    items: Vec<T>,
    index: usize,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        History {
            items: Vec::new(),
            index: 0,
        }
    }
}

/// One place a tab has been: a folder, or its results screen (spec 07 §6.2). A tab has at
/// most one results screen, kept in the tab while a folder is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Visit {
    Folder(Location),
    Results,
}

/// Entries kept; the oldest go first.
const MAX: usize = 100;

impl History {
    pub const MAX: usize = MAX;
}

impl<T: PartialEq> History<T> {
    pub fn current(&self) -> Option<&T> {
        self.items.get(self.index)
    }

    pub fn can_go_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.items.len()
    }

    /// Going to the current location again keeps the forward entries (refresh, reselecting).
    pub fn navigate(&mut self, to: T) {
        if self.current() == Some(&to) {
            return;
        }
        self.items.truncate(self.index + 1);
        self.items.push(to);
        if self.items.len() > MAX {
            self.items.drain(..self.items.len() - MAX);
        }
        self.index = self.items.len() - 1;
    }

    /// `None` leaves the state alone: enablement and execution can race.
    pub fn back(&mut self) -> Option<&T> {
        if !self.can_go_back() {
            return None;
        }
        self.index -= 1;
        self.current()
    }

    pub fn forward(&mut self) -> Option<&T> {
        if !self.can_go_forward() {
            return None;
        }
        self.index += 1;
        self.current()
    }
}
