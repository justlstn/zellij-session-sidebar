//! UI state shared by every plugin instance (all tabs, all sessions) through a small file.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Inside the plugin sandbox `/tmp` maps to Zellij's per-user temp dir, shared by all sessions.
pub const STATE_PATH: &str = "/tmp/zellij-session-sidebar.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedState {
    pub open: bool,
    pub expanded: BTreeSet<String>,
}

impl Default for SharedState {
    fn default() -> Self {
        SharedState {
            open: true,
            expanded: BTreeSet::new(),
        }
    }
}

pub fn load(path: &Path) -> SharedState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, state: &SharedState) -> std::io::Result<()> {
    let json = serde_json::to_string(state)?;
    let tmp = path.with_extension("json.tmp");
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
    fn roundtrip() {
        let path = temp_path("roundtrip");
        let mut state = SharedState {
            open: false,
            ..SharedState::default()
        };
        state.expanded.insert("blog".into());
        save(&path, &state).unwrap();
        assert_eq!(load(&path), state);
    }

    #[test]
    fn missing_empty_and_corrupt_files_give_default() {
        let path = temp_path("corrupt");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load(&path), SharedState::default());
        assert!(load(&path).open);
        std::fs::write(&path, "").unwrap();
        assert_eq!(load(&path), SharedState::default());
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load(&path), SharedState::default());
        // A later save repairs the file.
        save(&path, &SharedState::default()).unwrap();
        assert_eq!(load(&path), SharedState::default());
    }

    #[test]
    fn partial_file_keeps_defaults_for_missing_fields() {
        let path = temp_path("partial");
        std::fs::write(&path, r#"{"expanded":["a"]}"#).unwrap();
        let state = load(&path);
        assert!(state.open);
        assert!(state.expanded.contains("a"));
    }
}
