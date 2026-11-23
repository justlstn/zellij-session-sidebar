//! Flatten session views into selectable rows and keep the selection stable.

use std::collections::BTreeSet;

use crate::model::{PaneState, SessionView};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowKey {
    pub session: String,
    pub pane: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Session { session: usize },
    Entry { session: usize, entry: usize },
}

pub fn build_rows(sessions: &[SessionView], expanded: &BTreeSet<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (session, view) in sessions.iter().enumerate() {
        rows.push(Row::Session { session });
        let open = expanded.contains(&view.name) || view.badge == PaneState::NeedsYou;
        if open && !view.exited {
            rows.extend((0..view.entries.len()).map(|entry| Row::Entry { session, entry }));
        }
    }
    rows
}

pub fn row_key(sessions: &[SessionView], row: &Row) -> RowKey {
    match *row {
        Row::Session { session } => RowKey {
            session: sessions[session].name.clone(),
            pane: None,
        },
        Row::Entry { session, entry } => RowKey {
            session: sessions[session].name.clone(),
            pane: Some(sessions[session].entries[entry].pane_id),
        },
    }
}

pub fn find_selection(sessions: &[SessionView], rows: &[Row], previous: Option<&RowKey>) -> usize {
    let keys: Vec<RowKey> = rows.iter().map(|row| row_key(sessions, row)).collect();
    let session_row = |name: &str| {
        keys.iter()
            .position(|k| k.session == name && k.pane.is_none())
    };
    previous
        .and_then(|prev| {
            keys.iter()
                .position(|k| k == prev)
                .or_else(|| session_row(&prev.session))
        })
        .or_else(|| {
            sessions
                .iter()
                .find(|s| s.is_current)
                .and_then(|s| session_row(&s.name))
        })
        .unwrap_or(0)
}

pub fn move_selection(index: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let current = index.min(len - 1) as i64; // a stale index counts as the last row
    let target = current + delta as i64;
    target.clamp(0, len as i64 - 1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PaneEntry;

    fn entry(pane_id: u32) -> PaneEntry {
        PaneEntry {
            pane_id,
            label: format!("agent {pane_id}"),
            state: PaneState::Working,
            is_agent: true,
            since_ms: 0,
            blocked_kind: None,
            message: None,
        }
    }

    fn view(name: &str, badge: PaneState, panes: &[u32]) -> SessionView {
        SessionView {
            name: name.to_string(),
            is_current: false,
            exited: false,
            badge,
            working_agents: 0,
            entries: panes.iter().map(|&p| entry(p)).collect(),
        }
    }

    fn expanded(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn collapsed_by_default_entries_hidden() {
        let s = vec![
            view("a", PaneState::Working, &[1, 2]),
            view("b", PaneState::Idle, &[3]),
        ];
        let rows = build_rows(&s, &BTreeSet::new());
        assert_eq!(
            rows,
            vec![Row::Session { session: 0 }, Row::Session { session: 1 }]
        );
    }

    #[test]
    fn expanded_session_lists_entries() {
        let s = vec![
            view("a", PaneState::Working, &[1, 2]),
            view("b", PaneState::Idle, &[]),
        ];
        let rows = build_rows(&s, &expanded(&["a"]));
        assert_eq!(
            rows,
            vec![
                Row::Session { session: 0 },
                Row::Entry {
                    session: 0,
                    entry: 0
                },
                Row::Entry {
                    session: 0,
                    entry: 1
                },
                Row::Session { session: 1 },
            ]
        );
    }

    #[test]
    fn needs_you_auto_expands() {
        let s = vec![view("a", PaneState::NeedsYou, &[7])];
        let rows = build_rows(&s, &BTreeSet::new());
        assert_eq!(
            rows,
            vec![
                Row::Session { session: 0 },
                Row::Entry {
                    session: 0,
                    entry: 0
                }
            ]
        );
    }

    #[test]
    fn exited_never_expands() {
        let mut gone = view("z", PaneState::NeedsYou, &[1]);
        gone.exited = true;
        let rows = build_rows(&[gone], &expanded(&["z"]));
        assert_eq!(rows, vec![Row::Session { session: 0 }]);
    }

    #[test]
    fn row_key_identifies_session_and_pane() {
        let s = vec![view("a", PaneState::Working, &[5])];
        assert_eq!(
            row_key(&s, &Row::Session { session: 0 }),
            RowKey {
                session: "a".into(),
                pane: None
            }
        );
        assert_eq!(
            row_key(
                &s,
                &Row::Entry {
                    session: 0,
                    entry: 0
                }
            ),
            RowKey {
                session: "a".into(),
                pane: Some(5)
            }
        );
    }

    #[test]
    fn selection_survives_reorder_and_shrink() {
        let key = RowKey {
            session: "b".into(),
            pane: Some(7),
        };

        // Same pane still there, now at a different index.
        let s = vec![
            view("a", PaneState::Idle, &[]),
            view("b", PaneState::Working, &[6, 7]),
        ];
        let rows = build_rows(&s, &expanded(&["b"]));
        assert_eq!(find_selection(&s, &rows, Some(&key)), 3);

        // Pane 7 gone → the session row of b.
        let s = vec![
            view("a", PaneState::Idle, &[]),
            view("b", PaneState::Working, &[6]),
        ];
        let rows = build_rows(&s, &expanded(&["b"]));
        assert_eq!(find_selection(&s, &rows, Some(&key)), 1);

        // Session b gone → the current session's row.
        let mut current = view("c", PaneState::Idle, &[]);
        current.is_current = true;
        let s = vec![view("a", PaneState::Idle, &[]), current];
        let rows = build_rows(&s, &BTreeSet::new());
        assert_eq!(find_selection(&s, &rows, Some(&key)), 1);

        // Nothing matches, no current session, or empty list → 0.
        let s = vec![view("a", PaneState::Idle, &[])];
        let rows = build_rows(&s, &BTreeSet::new());
        assert_eq!(find_selection(&s, &rows, Some(&key)), 0);
        assert_eq!(find_selection(&[], &[], Some(&key)), 0);
        assert_eq!(find_selection(&s, &rows, None), 0);
    }

    #[test]
    fn move_selection_clamps() {
        assert_eq!(move_selection(0, -1, 3), 0);
        assert_eq!(move_selection(2, 1, 3), 2);
        assert_eq!(move_selection(1, 1, 3), 2);
        assert_eq!(move_selection(0, 1, 0), 0);
        assert_eq!(move_selection(5, -1, 3), 1);
    }
}
