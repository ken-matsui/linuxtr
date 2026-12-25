//! `~/.config/linuxtr/config.toml`. Every setting has MacTR's default.

use jiff::civil::Time;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Panel {
    Cpu,
    Gpu,
    Memory,
    Disk,
    System,
    Claude,
    Codex,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// From left to right.
    pub panels: [Panel; 5],
    /// 1 to 10, as in MacTR's settings.
    pub brightness: u8,
    /// For a panel mounted the other way round.
    pub upside_down: bool,
    /// Seconds between frames.
    pub interval: f64,
    /// Mount point of a second drive for the disk panel.
    pub external_disk: Option<PathBuf>,
    /// Turns the panel black at night.
    pub night: Option<Night>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Night {
    from: Time,
    to: Time,
}

impl Default for Config {
    fn default() -> Self {
        let panels = [Panel::Cpu, Panel::Gpu, Panel::Memory, Panel::Disk, Panel::System];
        Self { panels, brightness: 5, upside_down: false, interval: 1.0, external_disk: None, night: None }
    }
}

impl Config {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            other => other?,
        };
        let config: Self = toml::from_str(&text).map_err(std::io::Error::other)?;
        let valid = (1..=10).contains(&config.brightness) && (0.1..=60.0).contains(&config.interval);
        if valid { Ok(config) } else { Err(std::io::Error::other("a setting is out of range")) }
    }
}

impl Night {
    pub fn contains(&self, t: Time) -> bool {
        if self.from <= self.to { t >= self.from && t < self.to } else { t >= self.from || t < self.to }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_is_the_default() {
        let example: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        let default = Config::default();
        assert_eq!(example.panels, default.panels);
        assert_eq!((example.brightness, example.interval), (default.brightness, default.interval));
        assert!(example.night.is_none());
    }

    #[test]
    fn nights_span_midnight() {
        let c: Config = toml::from_str("night = { from = \"18:30\", to = \"09:00\" }").unwrap();
        let night = c.night.unwrap();
        let at = |h, m| night.contains(jiff::civil::time(h, m, 0, 0));
        assert!(at(18, 30) && at(23, 0) && at(3, 0) && at(8, 59));
        assert!(!at(9, 0) && !at(12, 0) && !at(18, 29));
    }
}
