//! Turn Zellij's `SessionUpdate` data into per-session view models.

use std::collections::BTreeMap;
use std::time::Duration;

use zellij_tile::prelude::*;
use zellij_utils::attention::{ProgramState, ProgramStatusRecord};

use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneState {
    NeedsYou,
    Failed,
    Working,
    Done,
    Idle,
}

impl PaneState {
    pub fn urgency(&self) -> u8 {
        match self {
            PaneState::NeedsYou => 4,
            PaneState::Failed => 3,
            PaneState::Working => 2,
            PaneState::Done => 1,
            PaneState::Idle => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneEntry {
    pub pane_id: u32,
    pub label: String,
    pub state: PaneState,
    pub is_agent: bool,
    pub since_ms: u64,
    pub blocked_kind: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionView {
    pub name: String,
    pub is_current: bool,
    pub exited: bool,
    pub badge: PaneState,
    pub working_agents: usize,
    pub entries: Vec<PaneEntry>,
}

pub fn done_key(session: &str, pane_id: u32) -> String {
    format!("{session}:{pane_id}")
}

fn program_state(record: &ProgramStatusRecord) -> PaneState {
    match record.state {
        Some(ProgramState::Blocked) => PaneState::NeedsYou,
        Some(ProgramState::Error) => PaneState::Failed,
        Some(ProgramState::Working) => PaneState::Working,
        Some(ProgramState::Done) => PaneState::Done,
        Some(ProgramState::Idle) | None => PaneState::Idle,
    }
}

fn attention_state(status: AttentionStatus) -> PaneState {
    match status {
        AttentionStatus::NeedsYou => PaneState::NeedsYou,
        AttentionStatus::Failed => PaneState::Failed,
        AttentionStatus::Working => PaneState::Working,
        AttentionStatus::Done => PaneState::Done,
        _ => PaneState::Idle,
    }
}

/// The most urgent program-status record that names an app, if any.
fn agent_record(pane: &PaneInfo) -> Option<&ProgramStatusRecord> {
    pane.program_status
        .iter()
        .filter(|r| r.app.is_some())
        .max_by_key(|r| program_state(r).urgency())
}

fn running_command(pane: &PaneInfo) -> Option<&str> {
    pane.command_state
        .running
        .as_ref()
        .and_then(|r| r.command.as_ref())
        .map(|c| c.text.as_str())
}

fn is_agent_command(command: &str, agents: &[String]) -> bool {
    let first = command.split_whitespace().next().unwrap_or("");
    let name = first.rsplit('/').next().unwrap_or(first);
    agents.iter().any(|a| a == name)
}

fn is_default_title(title: &str) -> bool {
    title.is_empty()
        || title
            .strip_prefix("Pane #")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn label(pane: &PaneInfo, app: Option<&str>) -> String {
    if !is_default_title(&pane.title) {
        return pane.title.clone();
    }
    app.or_else(|| running_command(pane))
        .map(str::to_string)
        .unwrap_or_else(|| format!("pane {}", pane.id))
}

fn pane_entry(
    session: &str,
    pane: &PaneInfo,
    config: &Config,
    seen_done: &BTreeMap<String, u64>,
) -> Option<PaneEntry> {
    if pane.is_plugin {
        return None;
    }
    let mut entry = if let Some(record) = agent_record(pane) {
        PaneEntry {
            pane_id: pane.id,
            label: label(pane, record.app.as_deref()),
            state: program_state(record),
            is_agent: true,
            since_ms: record.updated_ms,
            blocked_kind: record.kind.map(|k| format!("{k:?}").to_lowercase()),
            message: record.msg.clone(),
        }
    } else {
        let is_agent = running_command(pane).is_some_and(|c| is_agent_command(c, &config.agents));
        let state = attention_state(pane.attention.status);
        if !is_agent && !matches!(state, PaneState::NeedsYou | PaneState::Failed) {
            return None;
        }
        let attention = &pane.attention;
        PaneEntry {
            pane_id: pane.id,
            label: label(pane, None),
            state,
            is_agent,
            since_ms: if attention.since_ms != 0 { attention.since_ms } else { attention.changed_ms },
            blocked_kind: attention.detail.kind.map(|k| format!("{k:?}").to_lowercase()),
            message: None,
        }
    };
    if entry.state == PaneState::Done
        && seen_done.get(&done_key(session, pane.id)).is_some_and(|&seen| seen >= entry.since_ms)
    {
        entry.state = PaneState::Idle;
    }
    Some(entry)
}

fn all_panes(session: &SessionInfo) -> Vec<&PaneInfo> {
    let mut tabs: Vec<_> = session.panes.panes.iter().collect();
    tabs.sort_by_key(|(position, _)| **position);
    tabs.into_iter().flat_map(|(_, panes)| panes.iter()).collect()
}

pub fn build_sessions(
    sessions: &[SessionInfo],
    resurrectable: &[(String, Duration)],
    config: &Config,
    seen_done: &BTreeMap<String, u64>,
) -> Vec<SessionView> {
    let mut running: Vec<SessionView> = sessions
        .iter()
        .map(|session| {
            let entries: Vec<PaneEntry> = all_panes(session)
                .into_iter()
                .filter_map(|pane| pane_entry(&session.name, pane, config, seen_done))
                .collect();
            let badge = entries
                .iter()
                .map(|e| e.state)
                .max_by_key(|s| s.urgency())
                .unwrap_or(PaneState::Idle);
            let working_agents = entries
                .iter()
                .filter(|e| e.is_agent && e.state == PaneState::Working)
                .count();
            SessionView {
                name: session.name.clone(),
                is_current: session.is_current_session,
                exited: false,
                badge,
                working_agents,
                entries,
            }
        })
        .collect();
    running.sort_by(|a, b| a.name.cmp(&b.name));

    if config.show_exited {
        let mut exited: Vec<SessionView> = resurrectable
            .iter()
            .map(|(name, _)| SessionView {
                name: name.clone(),
                is_current: false,
                exited: true,
                badge: PaneState::Idle,
                working_agents: 0,
                entries: Vec::new(),
            })
            .collect();
        exited.sort_by(|a, b| a.name.cmp(&b.name));
        running.extend(exited);
    }
    running
}

pub fn current_done_acks(sessions: &[SessionInfo]) -> BTreeMap<String, u64> {
    sessions
        .iter()
        .filter(|s| s.is_current_session)
        .flat_map(|session| {
            all_panes(session).into_iter().filter_map(move |pane| {
                let record = agent_record(pane).filter(|r| program_state(r) == PaneState::Done)?;
                Some((done_key(&session.name, pane.id), record.updated_ms))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use zellij_utils::attention::{BlockedKind, ProgramState};

    fn build(sessions: &[SessionInfo]) -> Vec<SessionView> {
        build_sessions(sessions, &[], &Config::default(), &BTreeMap::new())
    }

    #[test]
    fn claude_fixture_is_one_done_agent() {
        let v = build(&[fixture_session("s", false)]);
        let e = &v[0].entries;
        assert_eq!(e.len(), 1);
        assert!(e[0].is_agent);
        assert_eq!(e[0].pane_id, 0);
        assert_eq!(e[0].label, "Sidebar test file");
        assert_eq!(e[0].state, PaneState::Done);
        assert_eq!(v[0].badge, PaneState::Done);
    }

    #[test]
    fn done_is_idle_once_seen() {
        let mut seen = BTreeMap::new();
        seen.insert(done_key("s", 0), u64::MAX);
        let v = build_sessions(&[fixture_session("s", false)], &[], &Config::default(), &seen);
        assert_eq!(v[0].entries[0].state, PaneState::Idle);
        assert_eq!(v[0].badge, PaneState::Idle);
    }

    #[test]
    fn blocked_maps_to_needs_you_with_kind_and_message() {
        let mut p = pane(4);
        let mut r = record(ProgramState::Blocked, 10);
        r.kind = Some(BlockedKind::Permission);
        r.msg = Some("approve Bash: ls".to_string());
        p.program_status = vec![r];
        let v = build(&[session("s", false, vec![p])]);
        let e = &v[0].entries[0];
        assert_eq!(e.state, PaneState::NeedsYou);
        assert_eq!(e.blocked_kind.as_deref(), Some("permission"));
        assert_eq!(e.message.as_deref(), Some("approve Bash: ls"));
        assert_eq!(e.since_ms, 10);
        assert_eq!(v[0].badge, PaneState::NeedsYou);
    }

    #[test]
    fn most_urgent_program_status_record_wins() {
        let mut p = pane(1);
        p.program_status = vec![
            record(ProgramState::Working, 1),
            record(ProgramState::Blocked, 2),
            record(ProgramState::Done, 3),
        ];
        let v = build(&[session("s", false, vec![p])]);
        assert_eq!(v[0].entries[0].state, PaneState::NeedsYou);
    }

    #[test]
    fn process_name_fallback_detects_agent() {
        let mut p = pane(2);
        p.command_state = running("/usr/bin/codex --foo");
        p.attention.status = AttentionStatus::Working;
        let v = build(&[session("s", false, vec![p])]);
        let e = &v[0].entries[0];
        assert!(e.is_agent);
        assert_eq!(e.state, PaneState::Working);
        assert_eq!(e.label, "/usr/bin/codex --foo");
    }

    #[test]
    fn non_agent_shown_only_when_failed_or_needs_you() {
        let mut failed = pane(1);
        failed.attention.status = AttentionStatus::Failed;
        let v = build(&[session("s", false, vec![failed])]);
        assert_eq!(v[0].entries.len(), 1);
        assert!(!v[0].entries[0].is_agent);
        assert_eq!(v[0].badge, PaneState::Failed);

        let mut noisy = pane(1);
        noisy.attention.status = AttentionStatus::NewOutput;
        let v = build(&[session("s", false, vec![noisy])]);
        assert!(v[0].entries.is_empty());
        assert_eq!(v[0].badge, PaneState::Idle);
    }

    #[test]
    fn plugin_panes_are_skipped() {
        let mut p = pane(9);
        p.is_plugin = true;
        p.attention.status = AttentionStatus::NeedsYou;
        let v = build(&[session("s", false, vec![p])]);
        assert!(v[0].entries.is_empty());
    }

    #[test]
    fn working_count_and_ordering() {
        let mut a1 = pane(1);
        a1.program_status = vec![record(ProgramState::Working, 1)];
        let mut a2 = pane(2);
        a2.program_status = vec![record(ProgramState::Working, 1)];
        let sessions = [session("b", false, vec![a1, a2]), session("a", true, vec![])];
        let resurrectable = [("z".to_string(), Duration::from_secs(5))];

        let v = build_sessions(&sessions, &resurrectable, &Config::default(), &BTreeMap::new());
        let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "z"]);
        assert_eq!(v[1].working_agents, 2);
        assert!(v[0].is_current);
        assert!(v[2].exited);
        assert!(v[2].entries.is_empty());

        let config = Config { show_exited: false, ..Config::default() };
        let v = build_sessions(&sessions, &resurrectable, &config, &BTreeMap::new());
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn label_falls_back_from_default_title() {
        let mut p = pane(3);
        p.program_status = vec![record(ProgramState::Working, 1)];
        let v = build(&[session("s", false, vec![p])]);
        assert_eq!(v[0].entries[0].label, "claude-code");
    }

    #[test]
    fn current_done_acks_only_for_current_session() {
        let acks = current_done_acks(&[fixture_session("s", true)]);
        let mut expected = BTreeMap::new();
        expected.insert(done_key("s", 0), fixture_done_updated_ms());
        assert_eq!(acks, expected);
        assert!(current_done_acks(&[fixture_session("s", false)]).is_empty());
    }
}
