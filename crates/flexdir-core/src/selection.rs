//! A pane's selection: names, not indexes or rows, so it survives sort, view changes and
//! rereads. Spec 03 §8.
//!
//! Every mutation returns whether the selected set changed; the anchor is not part of that.
use std::collections::{HashMap, HashSet};

use crate::text::Name;

/// `Name` equality is case-insensitive, so the set keeps the first spelling it was given.
///
/// The shell menu and a drag out take the names as the set gives them (spec 03 §16), and the
/// C# set gave them by storage place: places fill in the order names are added, and a name
/// added after a removal takes the place freed last. The places are kept here for that.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    places: Vec<Option<Name>>,
    /// Freed places, the last freed on top.
    free: Vec<usize>,
    at: HashMap<Name, usize>,
    /// Shift-range origin; `None` whenever the set is empty.
    anchor: Option<Name>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn contains(&self, name: &Name) -> bool {
        self.at.contains_key(name)
    }

    /// In the set's own order, which is not screen order: that belongs to the list.
    pub fn names(&self) -> impl Iterator<Item = &Name> {
        self.places.iter().flatten()
    }

    pub fn anchor(&self) -> Option<&Name> {
        self.anchor.as_ref()
    }

    fn add(&mut self, name: &Name) {
        if self.at.contains_key(name) {
            return;
        }
        let place = self.free.pop().unwrap_or(self.places.len());
        if place == self.places.len() {
            self.places.push(None);
        }
        self.places[place] = Some(name.clone());
        self.at.insert(name.clone(), place);
    }

    fn remove(&mut self, name: &Name) -> bool {
        let Some(place) = self.at.remove(name) else {
            return false;
        };
        self.places[place] = None;
        self.free.push(place);
        true
    }

    fn empty(&mut self) {
        self.places.clear();
        self.free.clear();
        self.at.clear();
    }

    pub fn select_single(&mut self, name: &Name) -> bool {
        let changed = self.len() != 1 || !self.contains(name);
        self.empty();
        self.add(name);
        self.anchor = Some(name.clone());
        changed
    }

    /// The anchor moves to the toggled name even when it was just unselected.
    pub fn toggle(&mut self, name: &Name) -> bool {
        if !self.remove(name) {
            self.add(name);
        }
        self.anchor = (!self.is_empty()).then(|| name.clone());
        true
    }

    /// Anchor to `name` in screen order, replacing the selection, spelled as in `order`. The
    /// anchor stays so Shift can change direction. Without a usable anchor or target (a list
    /// update raced the click) this is a single select, not an error.
    pub fn select_range<'a>(
        &mut self,
        name: &Name,
        order: impl IntoIterator<Item = &'a Name>,
    ) -> bool {
        let order: Vec<&Name> = order.into_iter().collect();
        let at = |n: &Name| order.iter().position(|&o| o == n);
        let (Some(from), Some(to)) = (self.anchor.as_ref().and_then(at), at(name)) else {
            return self.select_single(name);
        };
        let (start, end) = (from.min(to), from.max(to));
        self.empty();
        for &n in &order[start..=end] {
            self.add(n);
        }
        true
    }

    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        let changed = !self.is_empty();
        self.empty();
        changed
    }

    /// Drops names that no longer exist; the survivors keep their spelling.
    pub fn retain<'a>(&mut self, existing: impl IntoIterator<Item = &'a Name>) -> bool {
        let existing: HashSet<&Name> = existing.into_iter().collect();
        let before = self.len();
        for place in 0..self.places.len() {
            if let Some(gone) = self.places[place].take_if(|n| !existing.contains(n)) {
                self.at.remove(&gone);
                self.free.push(place);
            }
        }
        if self.is_empty() || self.anchor.as_ref().is_some_and(|a| !existing.contains(a)) {
            self.anchor = None;
        }
        self.len() != before
    }

    /// Takes a reconcile result as is (renames carried to the new name).
    pub fn replace(&mut self, names: impl IntoIterator<Item = Name>) -> bool {
        let names: Vec<Name> = names.into_iter().collect();
        let distinct: HashSet<&Name> = names.iter().collect();
        let changed = distinct.len() != self.len() || names.iter().any(|n| !self.contains(n));
        self.empty();
        for name in &names {
            self.add(name);
        }
        if self.anchor.as_ref().is_some_and(|a| !self.contains(a)) {
            self.anchor = None;
        }
        changed
    }
}
