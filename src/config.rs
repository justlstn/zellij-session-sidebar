use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub width: usize,
    pub side: Side,
    pub show_exited: bool,
    /// Draw Zellij's pane frame around the panel (it takes two of the `width` columns).
    pub border: bool,
    /// Shown in the frame when `border` is on.
    pub title: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            width: 22,
            side: Side::Right,
            show_exited: true,
            border: false,
            title: "sessions".to_string(),
        }
    }
}

impl Config {
    pub fn from_map(map: &BTreeMap<String, String>) -> Config {
        let mut config = Config::default();
        for (key, value) in map {
            let value = value.trim();
            if !config.apply(key, value) {
                eprintln!(
                    "zellij-session-sidebar: invalid value {value:?} for {key:?}, using default"
                );
            }
        }
        config
    }

    /// Apply one setting; returns `false` when the value is invalid. Unrelated keys are ignored.
    fn apply(&mut self, key: &str, value: &str) -> bool {
        match (key, value) {
            ("side", "left") => self.side = Side::Left,
            ("side", "right") => self.side = Side::Right,
            ("width", width) => match width.parse::<usize>() {
                Ok(width) if width > 0 => self.width = width,
                _ => return false,
            },
            ("show_exited", "true") => self.show_exited = true,
            ("show_exited", "false") => self.show_exited = false,
            ("title", title) => self.title = title.to_string(),
            ("border", "true") => self.border = true,
            ("border", "false") => self.border = false,
            ("side" | "show_exited" | "border", _) => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn defaults_when_empty() {
        let c = Config::from_map(&BTreeMap::new());
        assert_eq!(c.width, 22);
        assert_eq!(c.side, Side::Right);
        assert!(c.show_exited);
        assert!(!c.border);
        assert_eq!(c.title, "sessions");
    }

    #[test]
    fn title_can_be_renamed_or_emptied() {
        assert_eq!(
            Config::from_map(&map(&[("title", "Agents")])).title,
            "Agents"
        );
        assert_eq!(Config::from_map(&map(&[("title", "")])).title, "");
    }

    #[test]
    fn parses_all_keys() {
        let c = Config::from_map(&map(&[
            ("width", "30"),
            ("side", "left"),
            ("show_exited", "false"),
            ("border", "true"),
        ]));
        assert!(c.border);
        assert_eq!(c.width, 30);
        assert_eq!(c.side, Side::Left);
        assert!(!c.show_exited);
    }

    #[test]
    fn invalid_values_fall_back() {
        let d = Config::default();
        let c = Config::from_map(&map(&[
            ("width", "abc"),
            ("side", "up"),
            ("show_exited", "maybe"),
            ("border", "thick"),
        ]));
        assert_eq!(c, d);
        let c = Config::from_map(&map(&[("width", "0")]));
        assert_eq!(c.width, 22);
    }
}
