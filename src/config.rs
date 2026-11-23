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
    pub agents: Vec<String>,
    pub show_exited: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Floating,
            width: 22,
            side: Side::Right,
            agents: ["claude", "codex", "opencode", "aider", "gemini"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            show_exited: true,
        }
    }
}

impl Config {
    pub fn from_map(map: &BTreeMap<String, String>) -> Config {
        let mut config = Config::default();
        for (key, value) in map {
            let value = value.trim();
            let ok = match key.as_str() {
                "mode" => match value {
                    "floating" => Some(config.mode = Mode::Floating),
                    "docked" => Some(config.mode = Mode::Docked),
                    _ => None,
                },
                "side" => match value {
                    "left" => Some(config.side = Side::Left),
                    "right" => Some(config.side = Side::Right),
                    _ => None,
                },
                "width" => match value.parse::<usize>() {
                    Ok(width) if width > 0 => Some(config.width = width),
                    _ => None,
                },
                "agents" => Some(
                    config.agents = value.split_whitespace().map(str::to_string).collect(),
                ),
                "show_exited" => match value {
                    "true" => Some(config.show_exited = true),
                    "false" => Some(config.show_exited = false),
                    _ => None,
                },
                _ => Some(()), // unrelated keys are ignored
            };
            if ok.is_none() {
                eprintln!("zellij-session-sidebar: invalid value {value:?} for {key:?}, using default");
            }
        }
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn defaults_when_empty() {
        let c = Config::from_map(&BTreeMap::new());
        assert_eq!(c.mode, Mode::Floating);
        assert_eq!(c.width, 22);
        assert_eq!(c.side, Side::Right);
        assert_eq!(c.agents, vec!["claude", "codex", "opencode", "aider", "gemini"]);
        assert!(c.show_exited);
    }

    #[test]
    fn parses_all_keys() {
        let c = Config::from_map(&map(&[
            ("mode", "docked"),
            ("width", "30"),
            ("side", "left"),
            ("agents", "claude  foo"),
            ("show_exited", "false"),
        ]));
        assert_eq!(c.mode, Mode::Docked);
        assert_eq!(c.width, 30);
        assert_eq!(c.side, Side::Left);
        assert_eq!(c.agents, vec!["claude", "foo"]);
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
        ]));
        assert_eq!(c, d);
        let c = Config::from_map(&map(&[("width", "0")]));
        assert_eq!(c.width, 22);
    }
}
