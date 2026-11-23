mod config;
mod model;
mod pipe;
mod render;
mod rows;
mod shared;
mod tab_guard;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zellij_tile::prelude::*;

use config::{Config, Mode, Side};
use model::{build_sessions, LiveSession, PaneState, SessionView};
use rows::{build_rows, find_selection, move_selection, row_key, Row, RowKey};
use shared::{SharedState, STATE_PATH};

#[derive(Default)]
struct State {
    config: Config,
    permissions_granted: bool,
    /// The current session as last reported by `SessionUpdate` (own pane, tabs).
    current: Option<SessionInfo>,
    live: Vec<LiveSession>,
    resurrectable: Vec<(String, Duration)>,
    attention: Vec<GlobalSessionAttention>,
    views: Vec<SessionView>,
    rows: Vec<Row>,
    selected: usize,
    selected_key: Option<RowKey>,
    shared: SharedState,
    own_id: Option<u32>,
    own_focused: bool,
    in_active_tab: bool,
    viewport_columns: usize,
    /// A toggle that arrived before permissions were granted (eg. the message that launched us).
    pending_toggle: bool,
    applied_collapsed: Option<bool>,
    positioned: bool,
    scroll: usize,
    line_to_row: Vec<Option<usize>>,
    last_pane: tab_guard::LastPaneWatch,
    /// Tiled terminal panes in our tab as of the last update.
    tiled_terminals: BTreeSet<u32>,
}

register_plugin!(State);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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

    fn save_shared(&self) {
        if let Err(e) = shared::save(Path::new(STATE_PATH), &self.shared) {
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

    /// Track our own pane: focus, whether it is in the active tab, and the viewport width.
    fn track_own_pane(&mut self) {
        let own_id = self.own_id();
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let own_tab = current.panes.panes.iter().find_map(|(tab, panes)| {
            panes
                .iter()
                .find(|p| p.is_plugin && p.id == own_id)
                .map(|p| (*tab, p.is_focused))
        });
        let active_tab = current.tabs.iter().find(|t| t.active);
        if let Some(tab) = active_tab {
            // Floating panes live in the viewport (UI panes excluded), so position within it.
            self.viewport_columns = tab.viewport_columns;
        }
        let was_focused = self.own_focused;
        if let Some((in_active_tab, focused)) =
            pane_presence(own_tab, active_tab.map(|t| t.position))
        {
            self.in_active_tab = in_active_tab;
            self.own_focused = focused;
        }
        if let Some((position, _)) = own_tab {
            let tab_panes = current
                .panes
                .panes
                .get(&position)
                .map_or(&[][..], |p| &p[..]);
            if self.config.mode == Mode::Docked {
                // A pane opened while we are focused splits us; float it out of our column.
                let tiled: Vec<u32> = tab_panes
                    .iter()
                    .filter(|p| !p.is_plugin && !p.is_floating && !p.is_suppressed)
                    .map(|p| p.id)
                    .collect();
                for id in tab_guard::split_from_sidebar(was_focused, &self.tiled_terminals, &tiled)
                {
                    toggle_pane_embed_or_eject_for_pane_id_with_focus(PaneId::Terminal(id), true);
                }
                self.tiled_terminals = tiled.into_iter().collect();
            }
            // We keep the tab alive after its last pane closes; close it the way Zellij would.
            let terminals = tab_panes.iter().filter(|p| !p.is_plugin).count();
            if self.last_pane.update(terminals) {
                if let Some(tab) = current.tabs.iter().find(|t| t.position == position) {
                    close_tab_with_id(tab.tab_id as u64);
                }
            }
        }
    }

    fn apply_docked_visibility(&mut self) {
        let collapsed = !self.shared.open;
        if self.applied_collapsed != Some(collapsed) {
            set_self_collapsed(collapsed);
            // Open → reachable with normal pane navigation; closed → skipped.
            set_selectable(!collapsed);
            self.applied_collapsed = Some(collapsed);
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
            Some(true),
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
        focus_plugin_pane(own, self.config.mode == Mode::Floating, false);
    }

    fn toggle(&mut self) {
        match self.config.mode {
            Mode::Docked => {
                if !self.in_active_tab {
                    return;
                }
                self.shared = shared::load(Path::new(STATE_PATH));
                if !self.shared.open {
                    self.shared.open = true;
                    self.save_shared();
                    self.apply_docked_visibility();
                    self.focus_self();
                } else if !self.own_focused {
                    self.focus_self();
                } else {
                    self.close_docked();
                }
            }
            Mode::Floating => {
                if self.own_focused {
                    hide_self();
                } else {
                    show_self(true);
                    self.positioned = false; // show_self restores the default floating geometry
                    self.position_floating();
                    self.focus_self();
                }
            }
        }
    }

    /// Hand focus back to the panes (docked) or close the panel (floating).
    fn release(&mut self) {
        match self.config.mode {
            Mode::Docked => focus_last_pane(),
            Mode::Floating => hide_self(),
        }
        self.own_focused = false;
    }

    fn activate(&mut self, index: usize) {
        let Some(row) = self.rows.get(index).copied() else {
            return;
        };
        let after = after_jump(
            self.config.mode,
            matches!(row, Row::Entry { .. }),
            self.config.close_on_jump,
        );
        if after == AfterJump::Close {
            // Before jumping, so the session we land in already reads "closed".
            self.close_docked();
        }
        match row {
            Row::Session { session } => {
                let view = &self.views[session];
                if !view.is_current {
                    switch_session(Some(&view.name));
                }
            }
            Row::Entry { session, entry } => {
                let view = &self.views[session];
                let pane = PaneId::Terminal(view.entries[entry].pane_id);
                focus_session_pane(&view.name, pane);
            }
        }
        match after {
            AfterJump::Release => self.release(),
            AfterJump::Stay | AfterJump::Close => self.own_focused = false,
        }
    }

    /// Close the docked sidebar in every session.
    fn close_docked(&mut self) {
        self.shared = shared::load(Path::new(STATE_PATH));
        self.shared.open = false;
        self.save_shared();
        self.apply_docked_visibility();
        self.own_focused = false;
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

    fn style(&self, text: &str, kind: &LineKind, selected: bool) -> Text {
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
                if view.is_current && len > 3 {
                    let name_end = (3 + view.name.chars().count()).min(len);
                    styled = styled.color_range(2, 3..name_end);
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
                match self.config.mode {
                    Mode::Docked => self.apply_docked_visibility(),
                    Mode::Floating => self.position_floating(),
                }
                self.rebuild();
                true
            }
            Event::GlobalAttentionUpdate(global) => {
                self.attention = global.sessions;
                self.refresh_session_list();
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
        if selected_line < self.scroll {
            self.scroll = selected_line;
        } else if rows > 0 && selected_line >= self.scroll + rows {
            self.scroll = selected_line + 1 - rows;
        }
        // Keep the detail line under the selected row visible too.
        if let Some((_, None, _)) = lines.get(selected_line + 1) {
            if rows > 0 && selected_line + 1 >= self.scroll + rows {
                self.scroll = selected_line + 2 - rows;
            }
        }
        self.scroll = self.scroll.min(lines.len().saturating_sub(1));
        self.line_to_row.clear();
        for (y, (text, row, kind)) in lines.iter().skip(self.scroll).take(rows).enumerate() {
            let selected = *row == Some(self.selected) && self.own_focused;
            print_text_with_coordinates(self.style(text, kind, selected), 0, y, Some(cols), None);
            self.line_to_row.push(*row);
        }
    }
}

/// After Enter: should the sidebar hand focus back (docked) or close (floating)?
/// Docked + agent row: no — focus was just moved to that agent's pane.
/// Whether our pane is in the active tab and focused, from our `(tab position, focused)` and
/// the active tab's position. `None` means "keep what you had": an update without an active
/// tab comes from a moment with no client attached (e.g. mid session switch) and says nothing.
fn pane_presence(
    own_tab: Option<(usize, bool)>,
    active_tab: Option<usize>,
) -> Option<(bool, bool)> {
    let active_tab = active_tab?;
    Some(match own_tab {
        Some((position, focused)) => (position == active_tab, focused),
        None => (false, false),
    })
}

/// What happens to the sidebar after `Enter` (or a click) jumped somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterJump {
    /// Floating: hide. Docked: hand focus back to the panes.
    Release,
    /// Docked, on an agent: leave focus on the agent pane we just focused.
    Stay,
    /// Docked with `close_on_jump`: close the sidebar.
    Close,
}

fn after_jump(mode: Mode, on_entry: bool, close_on_jump: bool) -> AfterJump {
    match mode {
        Mode::Floating => AfterJump::Release,
        Mode::Docked if close_on_jump => AfterJump::Close,
        Mode::Docked if on_entry => AfterJump::Stay,
        Mode::Docked => AfterJump::Release,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docked_close_on_jump_closes_for_sessions_and_agents() {
        assert_eq!(after_jump(Mode::Docked, false, true), AfterJump::Close);
        assert_eq!(after_jump(Mode::Docked, true, true), AfterJump::Close);
    }

    #[test]
    fn after_jump_without_close_on_jump() {
        assert_eq!(after_jump(Mode::Docked, true, false), AfterJump::Stay);
        assert_eq!(after_jump(Mode::Docked, false, false), AfterJump::Release);
        // Floating always hides after a jump, close_on_jump or not.
        assert_eq!(after_jump(Mode::Floating, true, false), AfterJump::Release);
        assert_eq!(after_jump(Mode::Floating, false, true), AfterJump::Release);
    }

    #[test]
    fn pane_presence_from_own_tab_and_active_tab() {
        // (own tab position, own pane focused), active tab position → (in active tab, focused)
        assert_eq!(pane_presence(Some((0, true)), Some(0)), Some((true, true)));
        assert_eq!(
            pane_presence(Some((1, false)), Some(0)),
            Some((false, false))
        );
        assert_eq!(pane_presence(None, Some(0)), Some((false, false)));
    }

    #[test]
    fn update_without_active_tab_keeps_previous_state() {
        // While a client attaches, Zellij reports a moment with no client and no active tab;
        // taking that at face value made the toggle key ignored until focus moved.
        assert_eq!(pane_presence(Some((0, false)), None), None);
        assert_eq!(pane_presence(None, None), None);
    }
}
