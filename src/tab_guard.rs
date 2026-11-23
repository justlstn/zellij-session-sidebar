//! Keep a docked sidebar from changing how its tab behaves.
//!
//! - Zellij closes a tab when its last pane closes, but a docked sidebar is a pane too, so
//!   without [`LastPaneWatch`] the tab would stay open with nothing in it but the sidebar.
//! - Zellij opens a new pane by splitting the focused one, so a new pane opened while the
//!   sidebar is focused lands inside the narrow sidebar column; [`split_from_sidebar`] spots it.

use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub struct LastPaneWatch {
    had_terminal: bool,
}

impl LastPaneWatch {
    /// Feed the number of terminal panes now in our tab; returns `true` when the tab should
    /// close. Only the change from "had a terminal" to "has none" counts, so a tab that never
    /// had one (still loading, or plugin-only) is left alone, and it fires once.
    pub fn update(&mut self, terminals: usize) -> bool {
        let close = self.had_terminal && terminals == 0;
        self.had_terminal = terminals > 0;
        close
    }
}

/// Tiled terminal panes in our tab that were split off the sidebar: those that appeared since
/// the last update while the sidebar was focused.
pub fn split_from_sidebar(was_focused: bool, known: &BTreeSet<u32>, now: &[u32]) -> Vec<u32> {
    if !was_focused {
        return Vec::new();
    }
    now.iter()
        .copied()
        .filter(|id| !known.contains(id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u32]) -> BTreeSet<u32> {
        ids.iter().copied().collect()
    }

    #[test]
    fn new_pane_while_sidebar_focused_is_split_from_it() {
        assert_eq!(split_from_sidebar(true, &set(&[1]), &[1, 2]), vec![2]);
    }

    #[test]
    fn new_pane_while_another_pane_focused_is_left_alone() {
        assert!(split_from_sidebar(false, &set(&[1]), &[1, 2]).is_empty());
    }

    #[test]
    fn closed_or_unchanged_panes_are_not_reported() {
        assert!(split_from_sidebar(true, &set(&[1, 2]), &[1, 2]).is_empty());
        assert!(split_from_sidebar(true, &set(&[1, 2]), &[1]).is_empty());
    }

    #[test]
    fn closes_once_when_the_last_terminal_goes() {
        let mut watch = LastPaneWatch::default();
        assert!(!watch.update(2));
        assert!(!watch.update(1));
        assert!(watch.update(0));
        assert!(!watch.update(0), "fires only once");
    }

    #[test]
    fn tab_that_never_had_a_terminal_is_left_alone() {
        let mut watch = LastPaneWatch::default();
        assert!(!watch.update(0));
        assert!(!watch.update(0));
    }

    #[test]
    fn rearms_when_a_terminal_comes_back() {
        let mut watch = LastPaneWatch::default();
        watch.update(1);
        assert!(watch.update(0));
        assert!(!watch.update(1));
        assert!(watch.update(0));
    }
}
