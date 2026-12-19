use std::collections::HashSet;

use rusttree_core::NodeId;

/// How a click changes the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    /// Plain click: this item alone.
    Only,
    /// Ctrl: add or take out this item.
    Toggle,
    /// Shift: everything from the last clicked item to this one.
    Extend,
    /// Right click: keep a selection that already holds the item.
    ForMenu,
}

impl SelectMode {
    pub fn of_click(shift: bool, ctrl: bool) -> Self {
        match (shift, ctrl) {
            (true, _) => Self::Extend,
            (false, true) => Self::Toggle,
            (false, false) => Self::Only,
        }
    }
}

/// Selected items, with the one the keyboard moves from.
#[derive(Debug, Default)]
pub struct Selection {
    items: HashSet<NodeId>,
    /// The item acted on last.
    lead: Option<NodeId>,
    /// Where a Shift selection starts.
    anchor: Option<NodeId>,
}

impl Selection {
    pub fn lead(&self) -> Option<NodeId> {
        self.lead
    }

    pub fn contains(&self, id: NodeId) -> bool {
        self.items.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.items.iter().copied()
    }

    /// The item if exactly one is selected.
    pub fn single(&self) -> Option<NodeId> {
        self.lead.filter(|_| self.items.len() == 1)
    }

    pub fn set_only(&mut self, id: NodeId) {
        self.items.clear();
        self.items.insert(id);
        self.lead = Some(id);
        self.anchor = Some(id);
    }

    pub fn set_all(&mut self, listed: &[NodeId]) {
        self.items = listed.iter().copied().collect();
        self.lead = self
            .lead
            .filter(|id| self.items.contains(id))
            .or(listed.first().copied());
        self.anchor = self.lead;
    }

    /// Applies a click on `id`; `listed` gives the order of the list for a Shift selection.
    pub fn click(&mut self, id: NodeId, mode: SelectMode, listed: impl FnOnce() -> Vec<NodeId>) {
        match mode {
            SelectMode::Only => self.set_only(id),
            SelectMode::ForMenu => {
                if self.contains(id) {
                    self.lead = Some(id);
                } else {
                    self.set_only(id);
                }
            }
            SelectMode::Toggle => {
                if !self.items.remove(&id) {
                    self.items.insert(id);
                    self.lead = Some(id);
                } else if self.lead == Some(id) {
                    self.lead = self.items.iter().next().copied();
                }
                self.anchor = Some(id);
            }
            SelectMode::Extend => {
                let listed = listed();
                let place = |id: NodeId| listed.iter().position(|&other| other == id);
                match (self.anchor.and_then(place), place(id)) {
                    (Some(from), Some(to)) => {
                        let range = from.min(to)..=from.max(to);
                        self.items = listed[range].iter().copied().collect();
                        self.lead = Some(id);
                    }
                    _ => self.set_only(id),
                }
            }
        }
    }

    pub fn retain(&mut self, keep: impl Fn(NodeId) -> bool) {
        self.items.retain(|&id| keep(id));
        self.lead = self
            .lead
            .filter(|&id| keep(id))
            .or_else(|| self.items.iter().next().copied());
        self.anchor = self.anchor.filter(|&id| keep(id)).or(self.lead);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(range: std::ops::Range<u32>) -> Vec<NodeId> {
        range.map(NodeId).collect()
    }

    fn sorted(selection: &Selection) -> Vec<u32> {
        let mut out: Vec<u32> = selection.iter().map(|id| id.0).collect();
        out.sort_unstable();
        out
    }

    #[test]
    fn shift_selects_from_the_last_plain_click_both_ways() {
        let mut s = Selection::default();
        s.click(NodeId(5), SelectMode::Only, Vec::new);
        s.click(NodeId(7), SelectMode::Extend, || ids(0..10));
        assert_eq!(sorted(&s), [5, 6, 7]);
        s.click(NodeId(3), SelectMode::Extend, || ids(0..10));
        assert_eq!(sorted(&s), [3, 4, 5]);
        assert_eq!(s.lead(), Some(NodeId(3)));
    }

    #[test]
    fn ctrl_toggles_and_right_click_keeps_the_group() {
        let mut s = Selection::default();
        s.click(NodeId(1), SelectMode::Only, Vec::new);
        s.click(NodeId(4), SelectMode::Toggle, Vec::new);
        s.click(NodeId(1), SelectMode::ForMenu, Vec::new);
        assert_eq!(sorted(&s), [1, 4]);
        s.click(NodeId(1), SelectMode::Toggle, Vec::new);
        assert_eq!((sorted(&s), s.single()), (vec![4], Some(NodeId(4))));
        s.click(NodeId(9), SelectMode::ForMenu, Vec::new);
        assert_eq!(sorted(&s), [9]);
    }

    #[test]
    fn removed_items_leave_the_selection() {
        let mut s = Selection::default();
        s.set_all(&ids(0..4));
        s.retain(|id| id.0 > 2);
        assert_eq!((sorted(&s), s.lead()), (vec![3], Some(NodeId(3))));
    }
}
