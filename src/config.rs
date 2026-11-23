use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Floating,
    Docked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub mode: Mode,
    pub width: usize,
    pub side: Side,
    pub show_exited: bool,
    pub close_on_jump: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Floating,
            width: 22,
            side: Side::Right,
            show_exited: true,
            close_on_jump: false,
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
            ("mode", "floating") => self.mode = Mode::Floating,
            ("mode", "docked") => self.mode = Mode::Docked,
            ("side", "left") => self.side = Side::Left,
            ("side", "right") => self.side = Side::Right,
            ("width", width) => match width.parse::<usize>() {
                Ok(width) if width > 0 => self.width = width,
                _ => return false,
            },
            ("show_exited", "true") => self.show_exited = true,
            ("show_exited", "false") => self.show_exited = false,
            ("close_on_jump", "true") => self.close_on_jump = true,
            ("close_on_jump", "false") => self.close_on_jump = false,
            ("mode" | "side" | "show_exited" | "close_on_jump", _) => return false,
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
        assert_eq!(c.mode, Mode::Floating);
        assert_eq!(c.width, 22);
        assert_eq!(c.side, Side::Right);
        assert!(c.show_exited);
        assert!(!c.close_on_jump);
    }

    #[test]
    fn parses_all_keys() {
        let c = Config::from_map(&map(&[
            ("mode", "docked"),
            ("width", "30"),
            ("side", "left"),
            ("show_exited", "false"),
            ("close_on_jump", "true"),
        ]));
        assert!(c.close_on_jump);
        assert_eq!(c.mode, Mode::Docked);
        assert_eq!(c.width, 30);
        assert_eq!(c.side, Side::Left);
        assert!(!c.show_exited);
    }

    #[test]
    fn invalid_values_fall_back() {
        let d = Config::default();
        let c = Config::from_map(&map(&[
            ("mode", "sideways"),
            ("width", "abc"),
            ("side", "up"),
            ("show_exited", "maybe"),
            ("close_on_jump", "yes"),
        ]));
        assert_eq!(c, d);
        let c = Config::from_map(&map(&[("width", "0")]));
        assert_eq!(c.width, 22);
    }
}
