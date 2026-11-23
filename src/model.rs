//! Turn Zellij's session list and global attention into per-session view models.
//!
//! Zellij 0.46: `get_session_list()` gives every live and resurrectable session, and
//! `GlobalAttentionUpdate` gives the attention items (agents, failures, …) of every session.

use std::time::Duration;

use zellij_tile::prelude::*;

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

/// A running session as reported by `get_session_list()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSession {
    pub name: String,
    pub is_current: bool,
}

fn listed_state(status: AttentionStatus) -> Option<PaneState> {
    match status {
        AttentionStatus::NeedsYou => Some(PaneState::NeedsYou),
        AttentionStatus::Failed => Some(PaneState::Failed),
        AttentionStatus::Working => Some(PaneState::Working),
        AttentionStatus::Done => Some(PaneState::Done),
        // Zellij lists idle panes only when they report a program status (agents).
        AttentionStatus::Idle => Some(PaneState::Idle),
        _ => None,
    }
}

fn non_blank(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// One attention item → a sidebar entry, or `None` when it shouldn't be listed.
pub fn entry_from_item(item: &AttentionItem) -> Option<PaneEntry> {
    let PaneId::Terminal(pane_id) = item.pane_id else {
        return None;
    };
    let attention = &item.attention;
    if attention.is_muted() {
        return None;
    }
    let state = listed_state(attention.status)?;
    let detail = &attention.detail;
    let is_agent = state == PaneState::Idle
        || attention.source == Some(AttentionSource::ProgramStatus)
        || detail.app.is_some();
    // Other panes (a dev server, a finished build) are listed only when they need you.
    if !is_agent && !matches!(state, PaneState::NeedsYou | PaneState::Failed) {
        return None;
    }
    let title = sanitize_display_text(&item.pane_title);
    let label = non_blank(&title)
        .or(detail.app.as_deref())
        .map(str::to_string)
        .unwrap_or_else(|| format!("pane {pane_id}"));
    let message = detail
        .body
        .as_deref()
        .map(sanitize_display_text)
        .or_else(|| non_blank(&sanitize_display_text(&attention.text)).map(str::to_string));
    Some(PaneEntry {
        pane_id,
        label,
        state,
        is_agent,
        since_ms: if attention.since_ms != 0 {
            attention.since_ms
        } else {
            attention.changed_ms
        },
        blocked_kind: detail.kind.map(|k| format!("{k:?}").to_lowercase()),
        message,
    })
}

fn session_view(name: &str, is_current: bool, attention: &[GlobalSessionAttention]) -> SessionView {
    let entries: Vec<PaneEntry> = attention
        .iter()
        .filter(|s| s.name == name)
        .flat_map(|s| s.attention.items.iter())
        .filter_map(entry_from_item)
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
        name: name.to_string(),
        is_current,
        exited: false,
        badge,
        working_agents,
        entries,
    }
}

pub fn build_sessions(
    live: &[LiveSession],
    resurrectable: &[(String, Duration)],
    attention: &[GlobalSessionAttention],
    config: &Config,
) -> Vec<SessionView> {
    // Every session that answers attention scans is running too: a new one shows up there
    // before get_session_list() can see it.
    let mut running: Vec<LiveSession> = live.to_vec();
    for session in attention {
        if !running.iter().any(|s| s.name == session.name) {
            running.push(LiveSession {
                name: session.name.clone(),
                is_current: session.is_current,
            });
        }
    }
    let mut views: Vec<SessionView> = running
        .iter()
        .map(|s| session_view(&s.name, s.is_current, attention))
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name));

    if config.show_exited {
        let mut exited: Vec<SessionView> = resurrectable
            .iter()
            .filter(|(name, _)| !running.iter().any(|s| &s.name == name))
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
        views.extend(exited);
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(
        pane: PaneId,
        title: &str,
        status: AttentionStatus,
        source: Option<AttentionSource>,
    ) -> AttentionItem {
        AttentionItem {
            pane_id: pane,
            tab_id: 0,
            tab_name: "Tab #1".to_string(),
            pane_title: title.to_string(),
            attention: PaneAttention {
                status,
                source,
                since_ms: 100,
                ..Default::default()
            },
        }
    }

    fn agent(id: u32, title: &str, status: AttentionStatus, app: &str) -> AttentionItem {
        let mut i = item(
            PaneId::Terminal(id),
            title,
            status,
            Some(AttentionSource::ProgramStatus),
        );
        i.attention.detail.app = Some(app.to_string());
        i
    }

    fn session_attention(name: &str, items: Vec<AttentionItem>) -> GlobalSessionAttention {
        GlobalSessionAttention {
            name: name.to_string(),
            is_current: false,
            attention: SessionAttention {
                items,
                ..Default::default()
            },
        }
    }

    fn live(name: &str, is_current: bool) -> LiveSession {
        LiveSession {
            name: name.to_string(),
            is_current,
        }
    }

    #[test]
    fn working_program_status_item_is_agent() {
        let e = entry_from_item(&agent(
            12,
            "Fix the flaky CI jobs",
            AttentionStatus::Working,
            "codex",
        ))
        .unwrap();
        assert_eq!(e.pane_id, 12);
        assert!(e.is_agent);
        assert_eq!(e.state, PaneState::Working);
        assert_eq!(e.label, "Fix the flaky CI jobs");
        assert_eq!(e.since_ms, 100);
    }

    #[test]
    fn needs_you_carries_kind_and_message() {
        let mut i = agent(
            0,
            "Sidebar test file",
            AttentionStatus::NeedsYou,
            "claude-code",
        );
        i.attention.detail.kind = Some(BlockedKind::Permission);
        i.attention.detail.body = Some("approve Bash: ls".to_string());
        i.attention.text = "needs approval: approve Bash: ls".to_string();
        let e = entry_from_item(&i).unwrap();
        assert_eq!(e.state, PaneState::NeedsYou);
        assert_eq!(e.blocked_kind.as_deref(), Some("permission"));
        assert_eq!(e.message.as_deref(), Some("approve Bash: ls"));
    }

    #[test]
    fn message_falls_back_to_attention_text() {
        let mut i = agent(0, "x", AttentionStatus::NeedsYou, "claude-code");
        i.attention.text = "needs approval: approve Bash: ls".to_string();
        assert_eq!(
            entry_from_item(&i).unwrap().message.as_deref(),
            Some("needs approval: approve Bash: ls")
        );
    }

    #[test]
    fn new_output_and_quiet_are_not_listed() {
        for status in [AttentionStatus::NewOutput, AttentionStatus::Quiet] {
            assert_eq!(
                entry_from_item(&agent(1, "a", status, "claude-code")),
                None,
                "{status:?}"
            );
        }
    }

    #[test]
    fn idle_item_is_listed_as_idle_agent() {
        // Zellij only lists idle panes that report a program status, i.e. agents.
        let i = item(
            PaneId::Terminal(10),
            "Review the PR diff",
            AttentionStatus::Idle,
            None,
        );
        let e = entry_from_item(&i).unwrap();
        assert_eq!(e.state, PaneState::Idle);
        assert!(e.is_agent);
    }

    #[test]
    fn muted_and_plugin_items_are_skipped() {
        let mut muted = agent(1, "a", AttentionStatus::NeedsYou, "claude-code");
        muted.attention.muted = Some(MuteScope::Pane);
        assert_eq!(entry_from_item(&muted), None);
        let plugin = item(PaneId::Plugin(3), "bar", AttentionStatus::Failed, None);
        assert_eq!(entry_from_item(&plugin), None);
    }

    #[test]
    fn failed_shell_command_is_listed_but_not_an_agent() {
        let i = item(
            PaneId::Terminal(4),
            "dev server",
            AttentionStatus::Failed,
            Some(AttentionSource::ShellCommand),
        );
        let e = entry_from_item(&i).unwrap();
        assert!(!e.is_agent);
        assert_eq!(e.state, PaneState::Failed);
    }

    #[test]
    fn label_falls_back_to_app_then_pane_id() {
        let e = entry_from_item(&agent(5, "", AttentionStatus::Done, "claude-code")).unwrap();
        assert_eq!(e.label, "claude-code");
        let i = item(PaneId::Terminal(6), "  ", AttentionStatus::Failed, None);
        assert_eq!(entry_from_item(&i).unwrap().label, "pane 6");
    }

    #[test]
    fn since_falls_back_to_changed_ms() {
        let mut i = agent(1, "a", AttentionStatus::Working, "codex");
        i.attention.since_ms = 0;
        i.attention.changed_ms = 77;
        assert_eq!(entry_from_item(&i).unwrap().since_ms, 77);
    }

    #[test]
    fn sessions_badges_counts_and_order() {
        let attention = vec![
            session_attention(
                "b",
                vec![
                    agent(1, "one", AttentionStatus::Working, "codex"),
                    agent(2, "two", AttentionStatus::Working, "claude-code"),
                    item(
                        PaneId::Terminal(3),
                        "nvim",
                        AttentionStatus::NewOutput,
                        Some(AttentionSource::UnseenOutput),
                    ),
                ],
            ),
            session_attention(
                "c",
                vec![agent(1, "x", AttentionStatus::NeedsYou, "claude-code")],
            ),
        ];
        let sessions = [live("c", false), live("b", false), live("a", true)];
        let resurrectable = [("z".to_string(), Duration::from_secs(5))];

        let v = build_sessions(&sessions, &resurrectable, &attention, &Config::default());
        let names: Vec<&str> = v.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c", "z"]);
        assert!(v[0].is_current);
        assert_eq!(v[0].badge, PaneState::Idle);
        assert!(v[0].entries.is_empty());
        assert_eq!(v[1].entries.len(), 2);
        assert_eq!(v[1].working_agents, 2);
        assert_eq!(v[1].badge, PaneState::Working);
        assert_eq!(v[2].badge, PaneState::NeedsYou);
        assert!(v[3].exited);
        assert!(v[3].entries.is_empty());

        let config = Config {
            show_exited: false,
            ..Config::default()
        };
        assert_eq!(
            build_sessions(&sessions, &resurrectable, &attention, &config).len(),
            3
        );
    }

    #[test]
    fn non_agent_working_or_done_is_not_listed() {
        for status in [AttentionStatus::Working, AttentionStatus::Done] {
            let i = item(
                PaneId::Terminal(1),
                "dev server",
                status,
                Some(AttentionSource::ShellCommand),
            );
            assert_eq!(entry_from_item(&i), None, "{status:?}");
        }
        let attention = vec![session_attention(
            "b",
            vec![item(
                PaneId::Terminal(1),
                "build",
                AttentionStatus::Working,
                Some(AttentionSource::ShellCommand),
            )],
        )];
        let v = build_sessions(&[live("b", false)], &[], &attention, &Config::default());
        assert!(v[0].entries.is_empty());
        assert_eq!(v[0].badge, PaneState::Idle);
    }

    #[test]
    fn control_characters_are_removed_from_label_and_message() {
        let mut i = agent(
            1,
            "fix\tauth\nbug",
            AttentionStatus::NeedsYou,
            "claude-code",
        );
        i.attention.detail.body = Some("approve Bash:\nrm -rf \u{1b}[31mx".to_string());
        let e = entry_from_item(&i).unwrap();
        assert_eq!(e.label, "fixauthbug");
        assert!(!e.message.unwrap().chars().any(char::is_control));
    }

    #[test]
    fn resurrectable_name_that_is_also_live_is_not_duplicated() {
        let resurrectable = [("a".to_string(), Duration::from_secs(1))];
        let v = build_sessions(&[live("a", true)], &resurrectable, &[], &Config::default());
        assert_eq!(v.len(), 1);
        assert!(!v[0].exited);
    }

    #[test]
    fn session_known_only_from_attention_is_live() {
        // A new session answers attention scans before it writes the metadata that
        // get_session_list() reads, so for a while it is missing from `live`.
        let resurrectable = [("new".to_string(), Duration::from_secs(1))];
        let attention = vec![
            session_attention("a", vec![]),
            session_attention("new", vec![]),
        ];
        let v = build_sessions(
            &[live("a", true)],
            &resurrectable,
            &attention,
            &Config::default(),
        );
        let names: Vec<(&str, bool)> = v.iter().map(|s| (s.name.as_str(), s.exited)).collect();
        assert_eq!(names, vec![("a", false), ("new", false)]);
        assert!(v[0].is_current);
    }
}
