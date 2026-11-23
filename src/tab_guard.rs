//! Keep a docked sidebar from changing how its tab behaves.
//!
//! - Zellij closes a tab when its last pane closes, but a docked sidebar is a pane too, so
//!   without [`LastPaneWatch`] the tab would stay open with nothing in it but the sidebar.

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

#[cfg(test)]
mod tests {
    use super::*;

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
