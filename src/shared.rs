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
        assert!(load(&path).expanded.contains("a"));
    }
}
