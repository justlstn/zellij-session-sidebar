//! UI state shared by every plugin instance (all tabs, all sessions) through a small file.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Inside the plugin sandbox `/tmp` maps to Zellij's per-user temp dir, shared by all sessions.
pub const STATE_PATH: &str = "/tmp/zellij-session-sidebar.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedState {
    pub expanded: BTreeSet<String>,
    /// Left by a panel just before it switched session, for the panel of the session it went to.
    pub handoff: Option<Handoff>,
}

/// What the panel of `session` should do when you arrive there: open (focused or not) or close.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    pub session: String,
    pub open: bool,
    pub focus: bool,
    /// The agent pane jumped to, which gets focus when the panel does not.
    pub pane: Option<u32>,
    pub at_ms: u64,
}

/// A handoff older than this was left by a switch that never arrived; ignore it.
pub const HANDOFF_FRESH_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    Show { focus: bool, pane: Option<u32> },
    Hide,
}

/// What the panel of `session` should do now with `handoff`, if it is fresh and meant for it.
/// A stamp slightly ahead of `now_ms` (another session's clock) counts as fresh.
pub fn arrival(handoff: Option<&Handoff>, session: &str, now_ms: u64) -> Option<Arrival> {
    let handoff = handoff?;
    if handoff.session != session || now_ms.saturating_sub(handoff.at_ms) > HANDOFF_FRESH_MS {
        return None;
    }
    Some(if handoff.open {
        Arrival::Show {
            focus: handoff.focus,
            pane: handoff.pane,
        }
    } else {
        Arrival::Hide
    })
}

pub fn load(path: &Path) -> SharedState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn temp_file(path: &Path, writer: &str) -> std::path::PathBuf {
    path.with_extension(format!("json.{writer}.tmp"))
}

/// Write through a temp file named after `writer`, so sidebars in other sessions saving at the
/// same moment never write into or rename each other's temp file.
pub fn save(path: &Path, state: &SharedState, writer: &str) -> std::io::Result<()> {
    let json = serde_json::to_string(state)?;
    let tmp = temp_file(path, writer);
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zss-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("state.json")
    }

    #[test]
    fn concurrent_writers_do_not_share_a_temp_file() {
        let path = Path::new("/tmp/zellij-session-sidebar.json");
        assert_ne!(temp_file(path, "1-100"), temp_file(path, "1-200"));
        assert_ne!(temp_file(path, "1-100"), path);
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let path = temp_path("tidy");
        save(&path, &SharedState::default(), "w").unwrap();
        assert!(!temp_file(&path, "w").exists());
    }

    fn handoff(session: &str, open: bool, focus: bool, at_ms: u64) -> Handoff {
        Handoff {
            session: session.into(),
            open,
            focus,
            pane: None,
            at_ms,
        }
    }

    #[test]
    fn handoff_roundtrips() {
        let path = temp_path("handoff");
        let state = SharedState {
            handoff: Some(handoff("b", true, false, 5)),
            ..SharedState::default()
        };
        save(&path, &state, "t").unwrap();
        assert_eq!(load(&path), state);
    }

    #[test]
    fn arrival_applies_a_fresh_handoff_for_this_session() {
        let at = |open, focus| handoff("b", open, focus, 1_000);
        assert_eq!(
            arrival(Some(&at(true, true)), "b", 5_000),
            Some(Arrival::Show {
                focus: true,
                pane: None
            })
        );
        assert_eq!(
            arrival(Some(&at(true, false)), "b", 5_000),
            Some(Arrival::Show {
                focus: false,
                pane: None
            })
        );
        let to_agent = Handoff {
            pane: Some(7),
            ..at(true, false)
        };
        assert_eq!(
            arrival(Some(&to_agent), "b", 5_000),
            Some(Arrival::Show {
                focus: false,
                pane: Some(7)
            })
        );
        assert_eq!(
            arrival(Some(&at(false, false)), "b", 5_000),
            Some(Arrival::Hide)
        );
    }

    #[test]
    fn arrival_ignores_other_sessions_stale_and_missing() {
        let h = handoff("b", true, false, 1_000);
        assert_eq!(arrival(Some(&h), "a", 5_000), None, "for another session");
        assert_eq!(arrival(Some(&h), "b", 1_000 + 10_001), None, "stale");
        assert!(
            arrival(Some(&h), "b", 1_000 + 10_000).is_some(),
            "just fresh"
        );
        assert_eq!(arrival(None, "b", 5_000), None);
    }

    #[test]
    fn arrival_tolerates_a_clock_slightly_ahead() {
        let h = handoff("b", true, false, 5_000);
        assert!(arrival(Some(&h), "b", 4_000).is_some());
    }

    #[test]
    fn roundtrip() {
        let path = temp_path("roundtrip");
        let mut state = SharedState::default();
        state.expanded.insert("blog".into());
        save(&path, &state, "t").unwrap();
        assert_eq!(load(&path), state);
    }

    #[test]
    fn missing_empty_and_corrupt_files_give_default() {
        let path = temp_path("corrupt");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load(&path), SharedState::default());
        std::fs::write(&path, "").unwrap();
        assert_eq!(load(&path), SharedState::default());
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load(&path), SharedState::default());
        // A later save repairs the file.
        save(&path, &SharedState::default(), "t").unwrap();
        assert_eq!(load(&path), SharedState::default());
    }

    #[test]
    fn file_from_an_older_version_still_loads() {
        let path = temp_path("older");
        std::fs::write(&path, r#"{"open":false,"expanded":["a"]}"#).unwrap();
        let state = load(&path);
        assert!(state.expanded.contains("a"));
        assert_eq!(state.handoff, None);
    }
}
