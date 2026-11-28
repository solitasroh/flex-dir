//! A pane's selection: names, not indexes or rows, so it survives sort, view changes and
//! rereads. Spec 03 §8.
//!
//! Every mutation returns whether the selected set changed; the anchor is not part of that.
use std::collections::HashSet;

use crate::text::Name;

/// `Name` equality is case-insensitive, so the set keeps the first spelling it was given.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    names: HashSet<Name>,
    /// Shift-range origin; `None` whenever the set is empty.
    anchor: Option<Name>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn contains(&self, name: &Name) -> bool {
        self.names.contains(name)
    }

    /// No order: screen order belongs to the list.
    pub fn names(&self) -> impl Iterator<Item = &Name> {
        self.names.iter()
    }

    pub fn anchor(&self) -> Option<&Name> {
        self.anchor.as_ref()
    }

    pub fn select_single(&mut self, name: &Name) -> bool {
        let changed = self.names.len() != 1 || !self.names.contains(name);
        self.names.clear();
        self.names.insert(name.clone());
        self.anchor = Some(name.clone());
        changed
    }

    /// The anchor moves to the toggled name even when it was just unselected.
    pub fn toggle(&mut self, name: &Name) -> bool {
        if !self.names.remove(name) {
            self.names.insert(name.clone());
        }
        self.anchor = (!self.names.is_empty()).then(|| name.clone());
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
        self.names.clear();
        self.names
            .extend(order[start..=end].iter().map(|&n| n.clone()));
        true
    }

    pub fn clear(&mut self) -> bool {
        self.anchor = None;
        let changed = !self.names.is_empty();
        self.names.clear();
        changed
    }

    /// Drops names that no longer exist; the survivors keep their spelling.
    pub fn retain<'a>(&mut self, existing: impl IntoIterator<Item = &'a Name>) -> bool {
        let existing: HashSet<&Name> = existing.into_iter().collect();
        let before = self.names.len();
        self.names.retain(|n| existing.contains(n));
        if self.names.is_empty() || self.anchor.as_ref().is_some_and(|a| !existing.contains(a)) {
            self.anchor = None;
        }
        self.names.len() != before
    }

    /// Takes a reconcile result as is (renames carried to the new name).
    pub fn replace(&mut self, names: impl IntoIterator<Item = Name>) -> bool {
        let replacement: HashSet<Name> = names.into_iter().collect();
        let changed = replacement != self.names;
        self.names = replacement;
        if self
            .anchor
            .as_ref()
            .is_some_and(|a| !self.names.contains(a))
        {
            self.anchor = None;
        }
        changed
    }
}
