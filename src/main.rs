mod config;
mod model;
mod pipe;
mod render;
mod rows;
mod shared;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zellij_tile::prelude::*;

use config::{Config, Side};
use model::{build_sessions, LiveSession, PaneState, SessionView};
use rows::{build_rows, find_selection, move_selection, row_key, Row, RowKey};
use shared::{Arrival, Handoff, SharedState, STATE_PATH};

#[derive(Default)]
struct State {
    config: Config,
    permissions_granted: bool,
    /// The current session as last reported by `SessionUpdate` (own pane, tabs).
    current: Option<SessionInfo>,
    live: Vec<LiveSession>,
    resurrectable: Vec<(String, Duration)>,
    attention: Vec<GlobalSessionAttention>,
    /// Zellij's attention tracking is off (`attention { enabled false }`), so no agents show.
    attention_disabled: bool,
    views: Vec<SessionView>,
    rows: Vec<Row>,
    selected: usize,
    selected_key: Option<RowKey>,
    shared: SharedState,
    own_id: Option<u32>,
    own_focused: bool,
    /// Positions of the tab holding our pane and of the active tab.
    own_tab: Option<usize>,
    active_tab: Option<usize>,
    /// The tiled pane last focused in the active tab, to hand focus back to (`keep_open`).
    last_tiled: Option<u32>,
    viewport_columns: usize,
    /// A toggle that arrived before permissions were granted (eg. the message that launched us).
    pending_toggle: bool,
    positioned: bool,
    scroll: usize,
    line_to_row: Vec<Option<usize>>,
}

register_plugin!(State);

fn since_epoch() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn now_ms() -> u64 {
    since_epoch().as_millis() as u64
}

fn now_nanos() -> u128 {
    since_epoch().as_nanos()
}

/// What a printed line is, for styling.
enum LineKind {
    Session(usize),
    Entry(usize, usize),
    Detail,
}

impl State {
    fn own_id(&mut self) -> u32 {
        *self
            .own_id
            .get_or_insert_with(|| get_plugin_ids().plugin_id)
    }

    fn save_shared(&mut self) {
        // Plugin ids repeat across sessions; the clock tells sessions apart.
        let writer = format!("{}-{}", self.own_id(), now_nanos());
        if let Err(e) = shared::save(Path::new(STATE_PATH), &self.shared, &writer) {
            eprintln!("zellij-session-sidebar: cannot save state: {e}");
        }
    }

    /// Rebuild views and rows from the latest data, keeping the selection on the same item.
    fn rebuild(&mut self) {
        self.views = build_sessions(
            &self.live,
            &self.resurrectable,
            &self.attention,
            &self.config,
        );
        self.rows = build_rows(&self.views, &self.shared.expanded);
        self.selected = find_selection(&self.views, &self.rows, self.selected_key.as_ref());
        self.remember_selection();
    }

    /// Fetch every live and resurrectable session. Never call this from `SessionUpdate`:
    /// doing so makes Zellij send another `SessionUpdate` (a tight loop).
    fn refresh_session_list(&mut self) {
        match get_session_list() {
            Ok(snapshot) => {
                self.live = snapshot
                    .live_sessions
                    .iter()
                    .map(|s| LiveSession {
                        name: s.name.clone(),
                        is_current: s.is_current_session,
                    })
                    .collect();
                self.resurrectable = snapshot.resurrectable_sessions;
            }
            Err(e) => eprintln!("zellij-session-sidebar: cannot list sessions: {e}"),
        }
    }

    fn remember_selection(&mut self) {
        self.selected_key = self
            .rows
            .get(self.selected)
            .map(|row| row_key(&self.views, row));
    }

    /// Track our own pane's focus and the viewport width.
    fn track_own_pane(&mut self) {
        let own_id = self.own_id();
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let own = current.panes.panes.iter().find_map(|(tab, panes)| {
            panes
                .iter()
                .find(|p| p.is_plugin && p.id == own_id)
                .map(|p| (*tab, p.is_focused))
        });
        let active_tab = current.tabs.iter().find(|t| t.active);
        if let Some(tab) = active_tab {
            // Floating panes live in the viewport (UI panes excluded), so position within it.
            self.viewport_columns = tab.viewport_columns;
            self.active_tab = Some(tab.position);
            self.own_tab = own.map(|(tab, _)| tab);
            let focused_tiled = current.panes.panes.get(&tab.position).and_then(|panes| {
                panes
                    .iter()
                    .find(|p| p.is_focused && !p.is_plugin && !p.is_floating && !p.is_suppressed)
            });
            if let Some(pane) = focused_tiled {
                self.last_tiled = Some(pane.id);
            }
        }
        if let Some(focused) = own_focus(own.map(|(_, f)| f), active_tab.is_some()) {
            self.own_focused = focused;
        }
    }

    fn position_floating(&mut self) {
        if self.positioned || self.viewport_columns == 0 {
            return;
        }
        let x = match self.config.side {
            Side::Left => "0".to_string(),
            Side::Right => self
                .viewport_columns
                .saturating_sub(self.config.width)
                .to_string(),
        };
        let coords = FloatingPaneCoordinates::new(
            Some(x),
            Some("0".into()),
            Some(self.config.width.to_string()),
            Some("100%".into()),
            Some(true),
            Some(!self.config.border),
        );
        if let Some(coords) = coords {
            let own = PaneId::Plugin(self.own_id());
            change_floating_panes_coordinates(vec![(own, coords)]);
            self.positioned = true;
        }
    }

    fn focus_self(&mut self) {
        set_selectable(true);
        let own = self.own_id();
        focus_plugin_pane(own, true, false);
    }

    fn toggle(&mut self) {
        match toggle_action(self.own_focused, self.own_tab, self.active_tab) {
            ToggleAction::Hide => self.release(),
            ToggleAction::Show { move_to } => self.show(move_to, true),
        }
    }

    /// Show the panel, first moving it to tab `move_to` when given, with or without focus.
    fn show(&mut self, move_to: Option<usize>, focus: bool) {
        let own = PaneId::Plugin(self.own_id());
        if let Some(tab) = move_to {
            // Bring the hidden panel over instead of switching to the tab it was left in.
            show_pane_with_id(own, true, false);
            break_panes_to_tab_with_index(&[own], tab, false);
            self.own_tab = Some(tab);
        }
        if focus {
            show_self(true);
        } else {
            show_pane_with_id(own, true, false);
        }
        self.positioned = false; // showing restores the default floating geometry
        self.position_floating();
        if focus {
            self.focus_self();
        }
    }

    /// Move focus from the panel to the tiled pane last used in the active tab, or the first one.
    fn focus_panes(&mut self) {
        let tiled: Vec<u32> = self
            .current
            .as_ref()
            .zip(self.active_tab)
            .and_then(|(current, tab)| current.panes.panes.get(&tab))
            .map(|panes| {
                panes
                    .iter()
                    .filter(|p| !p.is_plugin && !p.is_floating && !p.is_suppressed)
                    .map(|p| p.id)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(id) = pane_to_focus(self.last_tiled, &tiled) {
            focus_terminal_pane(id, false, false);
            self.own_focused = false;
        }
    }

    /// Apply a handoff left for this session by the panel you jumped from.
    fn arrive(&mut self) {
        // Only an update with an active tab has a client here; the last known tab may be from
        // an earlier visit.
        let Some(name) = self
            .current
            .as_ref()
            .filter(|c| c.tabs.iter().any(|t| t.active))
            .map(|c| c.name.clone())
        else {
            return;
        };
        let Some(arrival) = shared::arrival(self.shared.handoff.as_ref(), &name, now_ms()) else {
            return;
        };
        self.shared.handoff = None;
        self.save_shared();
        match arrival {
            Arrival::Show { focus, pane } => {
                let move_to = match toggle_action(false, self.own_tab, self.active_tab) {
                    ToggleAction::Show { move_to } => move_to,
                    ToggleAction::Hide => None,
                };
                self.show(move_to, focus);
                if !focus {
                    // The panel may have been left focused here; give focus to the panes.
                    match pane {
                        Some(id) => focus_terminal_pane(id, false, false),
                        None => self.focus_panes(),
                    }
                    self.own_focused = false;
                }
            }
            Arrival::Hide => self.release(),
        }
    }

    /// Close the panel.
    fn release(&mut self) {
        hide_self();
        self.own_focused = false;
    }

    fn activate(&mut self, index: usize) {
        let Some(row) = self.rows.get(index).copied() else {
            return;
        };
        let after = panel_after_jump(self.config.keep_open, self.config.keep_focus);
        let (session, pane) = match row {
            Row::Session { session } => (session, None),
            Row::Entry { session, entry } => (
                session,
                Some(PaneId::Terminal(self.views[session].entries[entry].pane_id)),
            ),
        };
        let view = &self.views[session];
        let name = view.name.clone();
        if !view.is_current {
            // Decided here, carried out by the panel of the session we land in (if it runs).
            self.shared = shared::load(Path::new(STATE_PATH));
            self.shared.handoff = Some(Handoff {
                session: name.clone(),
                open: after != PanelAfterJump::Hide,
                focus: after == PanelAfterJump::KeepFocus,
                pane: match pane {
                    Some(PaneId::Terminal(id)) => Some(id),
                    _ => None,
                },
                at_ms: now_ms(),
            });
            self.save_shared();
            // Hide before leaving: once switched, this session's panel is no longer ours to hide.
            if after == PanelAfterJump::Hide {
                self.release();
            }
            match pane {
                Some(pane) => focus_session_pane(&name, pane),
                None => switch_session(Some(&name)),
            }
            return;
        }
        match (pane, after) {
            (None, PanelAfterJump::Hide) => self.release(),
            (None, PanelAfterJump::FocusPanes) => self.focus_panes(),
            (None, PanelAfterJump::KeepFocus) => {}
            (Some(pane), after) => {
                if after == PanelAfterJump::Hide {
                    self.release();
                }
                focus_session_pane(&name, pane);
                match after {
                    PanelAfterJump::KeepFocus => self.focus_self(),
                    _ => self.own_focused = false,
                }
            }
        }
    }

    fn toggle_expanded(&mut self) {
        let Some(Row::Session { session }) = self.rows.get(self.selected).copied() else {
            return;
        };
        let view = &self.views[session];
        if view.exited {
            return;
        }
        let name = view.name.clone();
        self.shared = shared::load(Path::new(STATE_PATH));
        if !self.shared.expanded.remove(&name) {
            self.shared.expanded.insert(name);
        }
        self.save_shared();
        self.rebuild();
    }

    fn select(&mut self, delta: i32) {
        self.selected = move_selection(self.selected, delta, self.rows.len());
        self.remember_selection();
    }

    fn handle_key(&mut self, key: KeyWithModifier) -> bool {
        if !key.has_no_modifiers() {
            return false;
        }
        match key.bare_key {
            BareKey::Up | BareKey::Char('k') => self.select(-1),
            BareKey::Down | BareKey::Char('j') => self.select(1),
            BareKey::Tab => self.toggle_expanded(),
            BareKey::Enter => self.activate(self.selected),
            BareKey::Esc => self.release(),
            _ => return false,
        }
        true
    }

    fn handle_mouse(&mut self, mouse: Mouse) -> bool {
        match mouse {
            Mouse::LeftClick(line, _) if line >= 0 => {
                let row = self.line_to_row.get(line as usize).copied().flatten();
                if let Some(row) = row {
                    self.selected = row;
                    self.remember_selection();
                    self.activate(row);
                }
                true
            }
            Mouse::ScrollUp(_) => {
                self.select(-1);
                true
            }
            Mouse::ScrollDown(_) => {
                self.select(1);
                true
            }
            _ => false,
        }
    }

    fn lines(&self, width: usize) -> Vec<(String, Option<usize>, LineKind)> {
        let now = now_ms();
        let mut lines = Vec::new();
        if self.attention_disabled {
            lines.push((render::attention_off_line(width), None, LineKind::Detail));
        }
        for (index, row) in self.rows.iter().enumerate() {
            let selected = index == self.selected;
            match *row {
                Row::Session { session } => {
                    let view = &self.views[session];
                    let text = render::session_line(view, selected, width);
                    lines.push((text, Some(index), LineKind::Session(session)));
                    let expanded = self.shared.expanded.contains(&view.name);
                    if expanded && !view.exited && view.entries.is_empty() {
                        lines.push((render::empty_line(width), None, LineKind::Detail));
                    }
                }
                Row::Entry { session, entry } => {
                    let e = &self.views[session].entries[entry];
                    let text = render::entry_line(e, selected, now, width);
                    lines.push((text, Some(index), LineKind::Entry(session, entry)));
                    if selected && e.state == PaneState::NeedsYou {
                        if let Some(detail) = render::detail_line(e, width) {
                            lines.push((detail, None, LineKind::Detail));
                        }
                    }
                }
            }
        }
        lines
    }

    fn style(&self, text: &str, kind: &LineKind, selected: bool, width: usize) -> Text {
        let len = text.chars().count();
        let mut styled = Text::from(text);
        match *kind {
            LineKind::Session(session) => {
                let view = &self.views[session];
                let badge = render::badge_text(view);
                if view.exited {
                    styled = styled.dim_all();
                } else if text.ends_with(&badge) {
                    let start = len - badge.chars().count();
                    styled = color_state(styled, view.badge, start..len);
                }
                let name = render::session_name_range(view, width);
                if view.is_current && !name.is_empty() {
                    styled = styled.color_range(2, name);
                }
            }
            LineKind::Entry(session, entry) => {
                let state = self.views[session].entries[entry].state;
                if len > 4 {
                    styled = color_state(styled, state, 4..5);
                }
            }
            LineKind::Detail => styled = styled.dim_all(),
        }
        if selected {
            styled = styled.selected();
        }
        styled
    }
}

fn color_state(text: Text, state: PaneState, range: std::ops::Range<usize>) -> Text {
    match state {
        PaneState::NeedsYou => text.color_range(3, range),
        PaneState::Failed => text.error_color_range(range),
        PaneState::Working => text.color_range(2, range),
        PaneState::Done => text.success_color_range(range),
        PaneState::Idle => text,
    }
}

impl ZellijPlugin for State {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.config = Config::from_map(&configuration);
        self.shared = shared::load(Path::new(STATE_PATH));
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
        ]);
        subscribe(&[
            EventType::SessionUpdate,
            EventType::Key,
            EventType::Mouse,
            EventType::PermissionRequestResult,
            EventType::GlobalAttentionUpdate,
            EventType::SessionCountsUpdate,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(PermissionStatus::Granted) => {
                self.permissions_granted = true;
                let own = self.own_id();
                rename_plugin_pane(own, frame_title(&self.config.title));
                self.refresh_session_list();
                self.rebuild();
                if std::mem::take(&mut self.pending_toggle) {
                    self.toggle();
                }
                true
            }
            Event::PermissionRequestResult(PermissionStatus::Denied) => {
                eprintln!("zellij-session-sidebar: permissions denied");
                false
            }
            Event::SessionUpdate(sessions, _) => {
                self.current = sessions.into_iter().find(|s| s.is_current_session);
                if let Some(current) = &self.current {
                    // Until the first session list arrives, at least show the current session.
                    if self.live.is_empty() {
                        self.live.push(LiveSession {
                            name: current.name.clone(),
                            is_current: true,
                        });
                    }
                }
                self.shared = shared::load(Path::new(STATE_PATH));
                self.track_own_pane();
                self.position_floating();
                self.arrive();
                self.rebuild();
                true
            }
            Event::GlobalAttentionUpdate(global) => {
                // Most updates are an agent changing state; the session list only changes when
                // a session starts or ends.
                if sessions_changed(&self.attention, &global.sessions) {
                    self.refresh_session_list();
                }
                self.attention = global.sessions;
                self.attention_disabled = global.attention_disabled;
                self.rebuild();
                true
            }
            Event::SessionCountsUpdate(_) => {
                self.refresh_session_list();
                self.rebuild();
                true
            }
            Event::Key(key) => self.handle_key(key),
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            _ => false,
        }
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        let toggle = pipe::is_toggle(&message.name, &message.source, message.payload.as_deref());
        if !toggle {
            return false;
        }
        if self.permissions_granted {
            self.toggle();
        } else {
            self.pending_toggle = true;
        }
        true
    }

    fn render(&mut self, rows: usize, cols: usize) {
        let lines = self.lines(cols);
        let selected_line = lines
            .iter()
            .position(|(_, row, _)| *row == Some(self.selected))
            .unwrap_or(0);
        let has_detail = matches!(lines.get(selected_line + 1), Some((_, None, _)));
        self.scroll = scroll_to_show(self.scroll, selected_line, has_detail, rows, lines.len());
        self.line_to_row.clear();
        for (y, (text, row, kind)) in lines.iter().skip(self.scroll).take(rows).enumerate() {
            let selected = *row == Some(self.selected) && self.own_focused;
            print_text_with_coordinates(
                self.style(text, kind, selected, cols),
                0,
                y,
                Some(cols),
                None,
            );
            self.line_to_row.push(*row);
        }
    }
}

/// Whether our pane is focused, from its focus flag (`None`: not found) and whether the update
/// has an active tab. `None` means "keep what you had": an update without an active tab comes
/// from a moment with no client attached (e.g. mid session switch) and says nothing.
fn own_focus(own_focused: Option<bool>, has_active_tab: bool) -> Option<bool> {
    has_active_tab.then_some(own_focused.unwrap_or(false))
}

/// The pane name to set for `title`. Zellij shows its own "(cwd) - plugin location" for an
/// empty name, so an empty title becomes a single space: the shortest blank it will draw.
fn frame_title(title: &str) -> &str {
    if title.trim().is_empty() {
        " "
    } else {
        title
    }
}

/// Whether two attention updates list different sessions.
fn sessions_changed(before: &[GlobalSessionAttention], after: &[GlobalSessionAttention]) -> bool {
    !before
        .iter()
        .map(|s| &s.name)
        .eq(after.iter().map(|s| &s.name))
}

/// The first line to draw so the selected line (and its detail line, when it has one) is on
/// screen.
fn scroll_to_show(
    scroll: usize,
    selected_line: usize,
    has_detail: bool,
    rows: usize,
    total: usize,
) -> usize {
    if rows == 0 {
        return scroll;
    }
    // Never past the point where the last page starts, so a shrunk list fills the panel.
    let mut scroll = scroll.min(total.saturating_sub(rows));
    // The last line that must be visible; the detail only when there is room for both.
    let last = selected_line + usize::from(has_detail && rows > 1);
    if selected_line < scroll {
        scroll = selected_line;
    } else if last >= scroll + rows {
        scroll = last + 1 - rows;
    }
    scroll
}

/// The tiled pane to hand focus to: the one last used if it is still there, else the first.
fn pane_to_focus(last: Option<u32>, tiled: &[u32]) -> Option<u32> {
    last.filter(|id| tiled.contains(id))
        .or_else(|| tiled.first().copied())
}

/// What happens to the panel after `Enter` (or a click) jumps to a session or agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelAfterJump {
    Hide,
    /// Stay open, focus on the session's panes.
    FocusPanes,
    /// Stay open and focused.
    KeepFocus,
}

fn panel_after_jump(keep_open: bool, keep_focus: bool) -> PanelAfterJump {
    match (keep_open, keep_focus) {
        (false, _) => PanelAfterJump::Hide,
        (true, false) => PanelAfterJump::FocusPanes,
        (true, true) => PanelAfterJump::KeepFocus,
    }
}

/// What the toggle key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToggleAction {
    Hide,
    /// Show and focus the panel, first moving it to tab `move_to` when it is in another tab.
    Show {
        move_to: Option<usize>,
    },
}

/// From whether the panel is focused, the position of its tab and that of the active tab.
fn toggle_action(
    own_focused: bool,
    own_tab: Option<usize>,
    active_tab: Option<usize>,
) -> ToggleAction {
    if own_focused {
        return ToggleAction::Hide;
    }
    let move_to = match (own_tab, active_tab) {
        (Some(own), Some(active)) if own != active => Some(active),
        _ => None,
    };
    ToggleAction::Show { move_to }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_goes_to_the_last_used_tiled_pane_else_the_first() {
        assert_eq!(pane_to_focus(Some(3), &[1, 3]), Some(3));
        assert_eq!(
            pane_to_focus(Some(9), &[1, 3]),
            Some(1),
            "last one was closed"
        );
        assert_eq!(pane_to_focus(None, &[1, 3]), Some(1));
        assert_eq!(pane_to_focus(None, &[]), None);
    }

    #[test]
    fn panel_after_jump_from_options() {
        // (keep_open, keep_focus)
        assert_eq!(panel_after_jump(false, false), PanelAfterJump::Hide);
        assert_eq!(
            panel_after_jump(false, true),
            PanelAfterJump::Hide,
            "needs keep_open"
        );
        assert_eq!(panel_after_jump(true, false), PanelAfterJump::FocusPanes);
        assert_eq!(panel_after_jump(true, true), PanelAfterJump::KeepFocus);
    }

    #[test]
    fn empty_title_is_the_closest_to_none_zellij_allows() {
        // An empty pane name makes Zellij fall back to "(cwd) - plugin location".
        assert_eq!(frame_title(""), " ");
        assert_eq!(frame_title("  "), " ");
        assert_eq!(frame_title("sessions"), "sessions");
    }

    #[test]
    fn says_so_when_attention_is_off() {
        let mut state = State {
            live: vec![LiveSession {
                name: "blog".into(),
                is_current: true,
            }],
            ..State::default()
        };
        state.rebuild();
        let first = |state: &State| state.lines(22)[0].0.clone();
        assert!(first(&state).contains("blog"));
        state.attention_disabled = true;
        assert_eq!(first(&state), render::attention_off_line(22));
        assert!(state.lines(22)[1].0.contains("blog"));
    }

    fn attention_of(names: &[&str]) -> Vec<GlobalSessionAttention> {
        names
            .iter()
            .map(|name| GlobalSessionAttention {
                name: name.to_string(),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn session_list_is_refetched_only_when_sessions_change() {
        let before = attention_of(&["blog", "tools"]);
        let mut busier = attention_of(&["blog", "tools"]);
        busier[0].attention.status = AttentionStatus::Working;
        assert!(
            !sessions_changed(&before, &busier),
            "only an agent's state changed"
        );
        assert!(sessions_changed(&before, &attention_of(&["blog"])));
        assert!(sessions_changed(
            &before,
            &attention_of(&["blog", "new", "tools"])
        ));
        assert!(sessions_changed(&before, &attention_of(&["blog", "other"])));
    }

    #[test]
    fn scroll_follows_the_selection() {
        // (scroll, selected line, has detail line, rows, total lines) → new scroll
        assert_eq!(scroll_to_show(0, 2, false, 5, 10), 0);
        assert_eq!(scroll_to_show(0, 7, false, 5, 10), 3);
        assert_eq!(scroll_to_show(5, 2, false, 5, 10), 2);
        assert_eq!(
            scroll_to_show(0, 4, true, 5, 10),
            1,
            "detail line pulled in"
        );
    }

    #[test]
    fn one_row_keeps_the_selected_row_over_its_detail() {
        assert_eq!(scroll_to_show(0, 4, true, 1, 10), 4);
    }

    #[test]
    fn shrunk_list_fills_the_panel() {
        assert_eq!(scroll_to_show(3, 1, false, 5, 4), 0, "everything fits");
        assert_eq!(
            scroll_to_show(7, 8, false, 5, 9),
            4,
            "no blank rows at the bottom"
        );
    }

    #[test]
    fn toggle_hides_a_focused_panel() {
        assert_eq!(toggle_action(true, Some(0), Some(0)), ToggleAction::Hide);
        assert_eq!(toggle_action(true, Some(0), Some(2)), ToggleAction::Hide);
    }

    #[test]
    fn toggle_shows_the_panel_in_the_active_tab() {
        // (focused, panel's tab position, active tab position)
        assert_eq!(
            toggle_action(false, Some(1), Some(1)),
            ToggleAction::Show { move_to: None }
        );
        assert_eq!(
            toggle_action(false, Some(0), Some(2)),
            ToggleAction::Show { move_to: Some(2) }
        );
        // Unknown either way: show it where it is.
        assert_eq!(
            toggle_action(false, None, Some(1)),
            ToggleAction::Show { move_to: None }
        );
        assert_eq!(
            toggle_action(false, Some(1), None),
            ToggleAction::Show { move_to: None }
        );
    }

    #[test]
    fn own_focus_from_pane_and_active_tab() {
        assert_eq!(own_focus(Some(true), true), Some(true));
        assert_eq!(own_focus(Some(false), true), Some(false));
        assert_eq!(own_focus(None, true), Some(false));
    }

    #[test]
    fn update_without_active_tab_keeps_previous_state() {
        // While a client attaches, Zellij reports a moment with no client and no active tab;
        // taking that at face value made the toggle key ignored until focus moved.
        assert_eq!(own_focus(Some(false), false), None);
        assert_eq!(own_focus(None, false), None);
    }
}
