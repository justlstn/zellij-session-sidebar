//! Turn session views and pane entries into fixed-width text lines.

use std::ops::Range;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::model::{PaneEntry, PaneState, SessionView};

/// Width in terminal columns (CJK and emoji take two).
fn columns(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Fit `s` into `width` columns, ending with `…` when it had to be cut.
pub fn truncate(s: &str, width: usize) -> String {
    if columns(s) <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width - 1 {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

pub fn format_age(ms: u64) -> String {
    let secs = ms / 1000;
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

fn glyph(state: PaneState) -> char {
    match state {
        PaneState::NeedsYou => '!',
        PaneState::Failed => '✗',
        PaneState::Working => '▶',
        PaneState::Done => '✓',
        PaneState::Idle => '·',
    }
}

pub fn badge_text(view: &SessionView) -> String {
    if view.exited {
        return "exited".to_string();
    }
    match view.badge {
        PaneState::Working if view.working_agents > 1 => format!("▶{}", view.working_agents),
        state => glyph(state).to_string(),
    }
}

/// `prefix` + `text` (truncated) + padding + `right`, exactly `width` columns.
/// `right` is dropped when it would leave no room for at least one column of `text`.
fn compose(prefix: &str, text: &str, right: &str, width: usize) -> String {
    compose_parts(prefix, text, right, width).0
}

/// [`compose`], plus where the shown `text` sits in the line, in characters.
fn compose_parts(prefix: &str, text: &str, right: &str, width: usize) -> (String, Range<usize>) {
    let prefix_len = columns(prefix);
    if width <= prefix_len {
        return (truncate(prefix, width).replace('…', " "), 0..0);
    }
    let right_len = columns(right);
    let show_right = right_len > 0 && prefix_len + 2 + right_len <= width;
    let room = width - prefix_len - if show_right { 1 + right_len } else { 0 };
    let text = truncate(text, room);
    let pad = room - columns(&text) + usize::from(show_right);
    let mut line = String::with_capacity(width * 3);
    line.push_str(prefix);
    line.push_str(&text);
    line.extend(std::iter::repeat_n(' ', pad));
    if show_right {
        line.push_str(right);
    }
    let start = prefix.chars().count();
    (line, start..start + text.chars().count())
}

fn marker(selected: bool) -> char {
    if selected {
        '›'
    } else {
        ' '
    }
}

fn session_parts(view: &SessionView, selected: bool, width: usize) -> (String, Range<usize>) {
    let current = if view.is_current { '●' } else { ' ' };
    let prefix = format!("{}{} ", marker(selected), current);
    compose_parts(&prefix, &view.name, &badge_text(view), width)
}

pub fn session_line(view: &SessionView, selected: bool, width: usize) -> String {
    session_parts(view, selected, width).0
}

/// Where the (possibly shortened) session name sits in its [`session_line`], in characters.
pub fn session_name_range(view: &SessionView, width: usize) -> Range<usize> {
    session_parts(view, false, width).1
}

pub fn entry_line(entry: &PaneEntry, selected: bool, now_ms: u64, width: usize) -> String {
    let prefix = format!("{}   {} ", marker(selected), glyph(entry.state));
    let right = match entry.state {
        PaneState::Working | PaneState::Done => format_age(now_ms.saturating_sub(entry.since_ms)),
        PaneState::NeedsYou => entry
            .blocked_kind
            .clone()
            .unwrap_or_else(|| "needs you".to_string()),
        PaneState::Failed => "failed".to_string(),
        PaneState::Idle => String::new(),
    };
    compose(&prefix, &entry.label, &right, width)
}

/// Shown above the list when Zellij's attention tracking is turned off: no agents will appear.
pub fn attention_off_line(width: usize) -> String {
    truncate(" attention is off", width)
}

pub fn empty_line(width: usize) -> String {
    truncate("     no agents", width)
}

pub fn detail_line(entry: &PaneEntry, width: usize) -> Option<String> {
    let message = entry.message.as_ref()?;
    if width < 12 {
        return None;
    }
    Some(truncate(&format!("     {message}"), width))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(name: &str, badge: PaneState) -> SessionView {
        SessionView {
            name: name.to_string(),
            is_current: false,
            exited: false,
            badge,
            working_agents: 0,
            entries: Vec::new(),
        }
    }

    fn entry(state: PaneState, since_ms: u64) -> PaneEntry {
        PaneEntry {
            pane_id: 1,
            label: "refactor auth".to_string(),
            state,
            is_agent: true,
            since_ms,
            blocked_kind: None,
            message: None,
        }
    }

    fn width_of(s: &str) -> usize {
        s.chars().count()
    }

    #[test]
    fn session_line_exact_width_with_badge() {
        let mut v = view("blog", PaneState::NeedsYou);
        v.is_current = true;
        let line = session_line(&v, false, 22);
        assert!(line.starts_with(" ● blog"), "{line:?}");
        assert!(line.ends_with('!'), "{line:?}");
        assert_eq!(width_of(&line), 22);
    }

    #[test]
    fn selected_marker_and_idle_badge() {
        let line = session_line(&view("tools", PaneState::Idle), true, 22);
        assert!(line.starts_with("›  tools"), "{line:?}");
        assert!(line.ends_with('·'), "{line:?}");
    }

    #[test]
    fn long_and_unicode_names_truncate_with_ellipsis() {
        let line = session_line(
            &view("проект-с-очень-длинным-именем", PaneState::Done),
            false,
            16,
        );
        assert_eq!(width_of(&line), 16);
        assert!(line.contains('…'), "{line:?}");
        assert!(line.ends_with('✓'), "{line:?}");
    }

    #[test]
    fn name_range_covers_only_the_name_shown() {
        let mut v = view("a-very-long-session-name", PaneState::NeedsYou);
        v.is_current = true;
        let line = session_line(&v, false, 12);
        assert_eq!(line, " ● a-very… !");
        assert_eq!(session_name_range(&v, 12), 3..10); // "a-very…", not the padding or badge
        assert_eq!(session_name_range(&view("blog", PaneState::Idle), 22), 3..7);
        assert!(session_name_range(&v, 2).is_empty());
    }

    #[test]
    fn working_count_badge() {
        let mut v = view("blog", PaneState::Working);
        v.working_agents = 2;
        assert_eq!(badge_text(&v), "▶2");
        v.working_agents = 1;
        assert_eq!(badge_text(&v), "▶");
        assert_eq!(badge_text(&view("x", PaneState::Failed)), "✗");
    }

    #[test]
    fn exited_badge() {
        let mut v = view("old", PaneState::Idle);
        v.exited = true;
        assert_eq!(badge_text(&v), "exited");
        assert!(session_line(&v, false, 22).ends_with("exited"));
    }

    #[test]
    fn entry_line_shows_age_and_kind() {
        let line = entry_line(&entry(PaneState::Working, 60_000), false, 100_000, 30);
        assert!(line.starts_with("    ▶ refactor auth"), "{line:?}");
        assert!(line.ends_with("40s"), "{line:?}");
        assert_eq!(width_of(&line), 30);

        let mut blocked = entry(PaneState::NeedsYou, 0);
        blocked.blocked_kind = Some("permission".to_string());
        assert!(entry_line(&blocked, true, 0, 30).ends_with("permission"));
        assert!(entry_line(&blocked, true, 0, 30).starts_with('›'));
        assert!(entry_line(&entry(PaneState::NeedsYou, 0), false, 0, 30).ends_with("needs you"));
        assert!(entry_line(&entry(PaneState::Failed, 0), false, 0, 30).ends_with("failed"));
    }

    #[test]
    fn clock_skew_does_not_underflow() {
        let line = entry_line(&entry(PaneState::Done, 200_000), false, 100_000, 30);
        assert!(line.ends_with("0s"), "{line:?}");
    }

    #[test]
    fn detail_line_only_with_message_and_room() {
        let mut e = entry(PaneState::NeedsYou, 0);
        assert_eq!(detail_line(&e, 30), None);
        e.message = Some("approve Bash: rm -rf /tmp/sidebar-test.txt".to_string());
        let d = detail_line(&e, 30).unwrap();
        assert!(d.starts_with("     approve Bash"), "{d:?}");
        assert!(width_of(&d) <= 30);
        assert_eq!(detail_line(&e, 11), None);
    }

    fn columns(s: &str) -> usize {
        unicode_width::UnicodeWidthStr::width(s)
    }

    #[test]
    fn wide_characters_fit_the_width_and_keep_the_badge() {
        let line = session_line(
            &view("漢字のセッション名前", PaneState::NeedsYou),
            false,
            16,
        );
        assert!(
            columns(&line) <= 16,
            "{line:?} is {} columns",
            columns(&line)
        );
        assert!(line.ends_with('!'), "{line:?}");
        let e = PaneEntry {
            label: "🚀🚀🚀🚀🚀🚀🚀🚀 deploy".to_string(),
            ..entry(PaneState::Failed, 0)
        };
        let line = entry_line(&e, false, 0, 20);
        assert!(
            columns(&line) <= 20,
            "{line:?} is {} columns",
            columns(&line)
        );
        assert!(line.ends_with("failed"), "{line:?}");
    }

    #[test]
    fn truncate_counts_columns() {
        assert_eq!(truncate("漢字漢字", 5), "漢字…");
        assert_eq!(truncate("漢字", 4), "漢字");
    }

    #[test]
    fn attention_off_line_fits() {
        assert_eq!(attention_off_line(22), " attention is off");
        assert_eq!(attention_off_line(8), " attent…");
    }

    #[test]
    fn empty_line_says_no_agents() {
        assert_eq!(empty_line(22), "     no agents");
        assert_eq!(empty_line(8), "     no…");
        assert_eq!(empty_line(0), "");
    }

    #[test]
    fn tiny_width_never_panics_or_overflows() {
        let mut v = view("a-long-session-name", PaneState::Working);
        v.working_agents = 3;
        let e = entry(PaneState::Working, 0);
        for w in 0..8 {
            assert!(width_of(&session_line(&v, true, w)) <= w, "session w={w}");
            assert!(
                width_of(&entry_line(&e, true, 5_000, w)) <= w,
                "entry w={w}"
            );
        }
    }

    #[test]
    fn truncate_rules() {
        assert_eq!(truncate("abc", 0), "");
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("ыйцук", 4), "ыйц…");
    }

    #[test]
    fn format_age_buckets() {
        assert_eq!(format_age(59_000), "59s");
        assert_eq!(format_age(180_000), "3m");
        assert_eq!(format_age(7_200_000), "2h");
        assert_eq!(format_age(172_800_000), "2d");
    }
}
