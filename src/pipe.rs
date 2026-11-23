//! Decide which pipe messages count as a sidebar toggle.

use zellij_tile::prelude::PipeSource;

pub const TOGGLE: &str = "toggle";

/// A CLI pipe (`zellij action pipe`) delivers its payload and then an end-of-stream message
/// with no payload; only the first counts. Keybinds and plugins send a single message.
pub fn is_toggle(name: &str, source: &PipeSource, payload: Option<&str>) -> bool {
    name == TOGGLE && !(matches!(source, PipeSource::Cli(_)) && payload.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybind_toggle_counts_once() {
        assert!(is_toggle("toggle", &PipeSource::Keybind, None));
    }

    #[test]
    fn cli_pipe_counts_payload_but_not_end_of_stream() {
        let cli = PipeSource::Cli("id".to_string());
        assert!(is_toggle("toggle", &cli, Some("x")));
        assert!(!is_toggle("toggle", &cli, None));
    }

    #[test]
    fn other_names_are_ignored() {
        assert!(!is_toggle("toggle_sidebar", &PipeSource::Keybind, None));
    }
}
