//! Test helpers: build `SessionInfo` from real `zellij action list-panes -a -j` output.

use std::collections::HashMap;
use zellij_tile::prelude::*;
use zellij_utils::attention::{
    CommandState, CommandText, CommandTextSource, ProgramState, ProgramStatusRecord,
    RunningCommand,
};

const CLAUDE_FIXTURE: &str = include_str!("../tests/fixtures/claude_session.json");

/// Group a list-panes JSON dump into a `PaneManifest` keyed by `tab_position`.
fn manifest_from_json(json: &str) -> PaneManifest {
    let values: Vec<serde_json::Value> = serde_json::from_str(json).expect("fixture json");
    let mut panes: HashMap<usize, Vec<PaneInfo>> = HashMap::new();
    for value in values {
        let tab = value["tab_position"].as_u64().unwrap_or(0) as usize;
        let pane: PaneInfo = serde_json::from_value(value).expect("pane info");
        panes.entry(tab).or_default().push(pane);
    }
    PaneManifest { panes }
}

/// The real Claude Code session captured during the spike (one Done agent, one shell).
pub fn fixture_session(name: &str, is_current: bool) -> SessionInfo {
    SessionInfo {
        name: name.to_string(),
        panes: manifest_from_json(CLAUDE_FIXTURE),
        is_current_session: is_current,
        ..Default::default()
    }
}

/// `updated_ms` of the Done record of the Claude pane in the fixture.
pub fn fixture_done_updated_ms() -> u64 {
    fixture_session("x", false)
        .panes
        .panes
        .values()
        .flatten()
        .flat_map(|p| p.program_status.iter())
        .map(|r| r.updated_ms)
        .next()
        .expect("fixture has a program status record")
}

/// A plain terminal pane with the given id.
pub fn pane(id: u32) -> PaneInfo {
    PaneInfo {
        id,
        is_plugin: false,
        title: format!("Pane #{id}"),
        ..Default::default()
    }
}

/// A program-status record as Claude Code reports it.
pub fn record(state: ProgramState, updated_ms: u64) -> ProgramStatusRecord {
    ProgramStatusRecord {
        state: Some(state),
        app: Some("claude-code".to_string()),
        updated_ms,
        ..Default::default()
    }
}

/// Command state with a foreground process detected by Zellij.
pub fn running(text: &str) -> CommandState {
    CommandState {
        running: Some(RunningCommand {
            command: Some(CommandText {
                text: text.to_string(),
                source: CommandTextSource::Process,
            }),
            started_ms: 1,
        }),
        ..Default::default()
    }
}

/// A session made of the given panes, all in tab 0.
pub fn session(name: &str, is_current: bool, panes: Vec<PaneInfo>) -> SessionInfo {
    let mut map = HashMap::new();
    map.insert(0, panes);
    SessionInfo {
        name: name.to_string(),
        panes: PaneManifest { panes: map },
        is_current_session: is_current,
        ..Default::default()
    }
}
