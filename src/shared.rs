//! UI state shared by every plugin instance (all tabs, all sessions) through a small file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Inside the plugin sandbox `/tmp` maps to Zellij's per-user temp dir, shared by all sessions.
pub const STATE_PATH: &str = "/tmp/zellij-session-sidebar.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedState {
    pub open: bool,
    pub expanded: BTreeSet<String>,
    pub seen_done: BTreeMap<String, u64>,
}

impl Default for SharedState {
    fn default() -> Self {
        SharedState { open: true, expanded: BTreeSet::new(), seen_done: BTreeMap::new() }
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

pub fn merge_acks(state: &mut SharedState, acks: &BTreeMap<String, u64>) -> bool {
    let mut changed = false;
    for (key, &value) in acks {
        let stored = state.seen_done.entry(key.clone()).or_insert(0);
        if value > *stored {
            *stored = value;
            changed = true;
        }
    }
    changed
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
        let mut state = SharedState::default();
        state.open = false;
        state.expanded.insert("blog".into());
        state.seen_done.insert("blog:3".into(), 42);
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

    #[test]
    fn merge_acks_reports_change_only_when_raised() {
        let mut state = SharedState::default();
        let acks = |v: u64| BTreeMap::from([("s:1".to_string(), v)]);
        assert!(merge_acks(&mut state, &acks(5)));
        assert!(!merge_acks(&mut state, &acks(5)));
        assert!(merge_acks(&mut state, &acks(9)));
        assert_eq!(state.seen_done["s:1"], 9);
        assert!(!merge_acks(&mut state, &acks(3)));
        assert_eq!(state.seen_done["s:1"], 9);
    }
}
