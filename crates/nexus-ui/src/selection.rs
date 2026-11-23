//! Pure row-selection model shared by the Processes and Services tables
//! (UX plan step 4b). No egui types: unit-testable without a UI.

use std::collections::HashSet;
use std::hash::Hash;

/// Modifier state for one row click.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClickMods {
    /// Shift: select the range from the anchor to the clicked row.
    pub range: bool,
    /// Cmd (macOS) or Ctrl: toggle the clicked row in the selection.
    pub toggle: bool,
}

/// A set of selected row keys plus the anchor and primary row.
#[derive(Debug, Clone)]
pub struct SelectionSet<K: Eq + Hash + Clone> {
    selected: HashSet<K>,
    anchor: Option<K>,
    primary: Option<K>,
}

impl<K: Eq + Hash + Clone> Default for SelectionSet<K> {
    fn default() -> Self {
        Self {
            selected: HashSet::new(),
            anchor: None,
            primary: None,
        }
    }
}

impl<K: Eq + Hash + Clone> SelectionSet<K> {
    pub fn contains(&self, key: &K) -> bool {
        self.selected.contains(key)
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// The most recently clicked selected row, if any.
    pub fn primary(&self) -> Option<&K> {
        self.primary.as_ref()
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.primary = None;
    }

    /// Selected keys in display order.
    pub fn in_order(&self, order: &[K]) -> Vec<K> {
        order
            .iter()
            .filter(|k| self.selected.contains(k))
            .cloned()
            .collect()
    }

    /// Applies one row click. `order` is the visible row order.
    pub fn click(&mut self, key: &K, mods: ClickMods, order: &[K]) {
        if mods.range
            && let Some(anchor) = self.anchor.clone()
            && let (Some(a), Some(b)) = (
                order.iter().position(|k| *k == anchor),
                order.iter().position(|k| k == key),
            )
        {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if !mods.toggle {
                self.selected.clear();
            }
            self.selected.extend(order[lo..=hi].iter().cloned());
            self.primary = Some(key.clone());
            return;
        }
        if mods.toggle {
            if !self.selected.remove(key) {
                self.selected.insert(key.clone());
                self.primary = Some(key.clone());
            } else if self.primary.as_ref() == Some(key) {
                self.primary = order.iter().find(|k| self.selected.contains(k)).cloned();
            }
            self.anchor = Some(key.clone());
            return;
        }
        self.selected.clear();
        self.selected.insert(key.clone());
        self.anchor = Some(key.clone());
        self.primary = Some(key.clone());
    }

    /// Right-click: keep the selection if the row is in it, else select only that row.
    pub fn context_target(&mut self, key: &K, order: &[K]) {
        if !self.selected.contains(key) {
            self.click(key, ClickMods::default(), order);
        } else {
            self.primary = Some(key.clone());
        }
    }

    /// Selects every key in `order`. The first row becomes the anchor and primary.
    pub fn select_all(&mut self, order: &[K]) {
        self.selected = order.iter().cloned().collect();
        self.anchor = order.first().cloned();
        self.primary = order.first().cloned();
    }

    /// Drops keys that are no longer in `order` (process exited, filter changed).
    pub fn prune(&mut self, order: &[K]) {
        let live: HashSet<&K> = order.iter().collect();
        self.selected.retain(|k| live.contains(k));
        if self.anchor.as_ref().is_some_and(|k| !live.contains(k)) {
            self.anchor = None;
        }
        if self.primary.as_ref().is_some_and(|k| !live.contains(k)) {
            self.primary = order.iter().find(|k| self.selected.contains(k)).cloned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Vec<u32> {
        vec![1, 2, 3, 4, 5]
    }
    const PLAIN: ClickMods = ClickMods {
        range: false,
        toggle: false,
    };
    const SHIFT: ClickMods = ClickMods {
        range: true,
        toggle: false,
    };
    const CMD: ClickMods = ClickMods {
        range: false,
        toggle: true,
    };

    #[test]
    fn plain_click_replaces_selection() {
        let mut s = SelectionSet::default();
        s.click(&2, PLAIN, &order());
        s.click(&4, PLAIN, &order());
        assert_eq!(s.in_order(&order()), vec![4]);
        assert_eq!(s.primary(), Some(&4));
    }

    #[test]
    fn shift_selects_range_from_anchor_both_directions() {
        let mut s = SelectionSet::default();
        s.click(&2, PLAIN, &order());
        s.click(&4, SHIFT, &order());
        assert_eq!(s.in_order(&order()), vec![2, 3, 4]);
        s.click(&1, SHIFT, &order());
        assert_eq!(s.in_order(&order()), vec![1, 2]);
    }

    #[test]
    fn every_selected_row_reports_contained_for_highlighting() {
        let mut s = SelectionSet::default();
        s.click(&1, PLAIN, &order());
        s.click(&3, SHIFT, &order());
        // Row highlight uses `contains`, not the primary key alone.
        for k in [1, 2, 3] {
            assert!(s.contains(&k), "row {k} must be highlighted");
        }
        assert!(!s.contains(&4));
    }

    #[test]
    fn shift_without_anchor_acts_as_plain_click() {
        let mut s = SelectionSet::default();
        s.click(&3, SHIFT, &order());
        assert_eq!(s.in_order(&order()), vec![3]);
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut s = SelectionSet::default();
        s.click(&1, PLAIN, &order());
        s.click(&3, CMD, &order());
        assert_eq!(s.in_order(&order()), vec![1, 3]);
        s.click(&3, CMD, &order());
        assert_eq!(s.in_order(&order()), vec![1]);
        assert_eq!(s.primary(), Some(&1));
    }

    #[test]
    fn context_target_keeps_multi_selection_or_replaces() {
        let mut s = SelectionSet::default();
        s.click(&1, PLAIN, &order());
        s.click(&3, SHIFT, &order());
        s.context_target(&2, &order());
        assert_eq!(s.in_order(&order()), vec![1, 2, 3]);
        s.context_target(&5, &order());
        assert_eq!(s.in_order(&order()), vec![5]);
    }

    #[test]
    fn prune_drops_missing_keys_and_fixes_primary() {
        let mut s = SelectionSet::default();
        s.click(&1, PLAIN, &order());
        s.click(&4, CMD, &order());
        s.prune(&[1, 2, 3]);
        assert_eq!(s.in_order(&[1, 2, 3]), vec![1]);
        assert_eq!(s.primary(), Some(&1));
        s.prune(&[2]);
        assert!(s.is_empty());
        assert_eq!(s.primary(), None);
    }

    #[test]
    fn clear_resets_everything() {
        let mut s = SelectionSet::default();
        s.click(&1, PLAIN, &order());
        s.clear();
        assert!(s.is_empty());
        assert_eq!(s.primary(), None);
    }

    #[test]
    fn select_all_picks_every_visible_row() {
        let mut s: SelectionSet<u32> = SelectionSet::default();
        s.select_all(&[4, 5, 6]);
        assert_eq!(s.len(), 3);
        assert_eq!(s.primary(), Some(&4));
        s.clear();
        assert!(s.is_empty());
    }
}
