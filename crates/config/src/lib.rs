//! Shell configuration, shared by the shell and the settings app.
//! Stored as TOML in `$XDG_CONFIG_HOME/niri-gtk-shell/config.toml`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub clock: Clock,
    pub modules: Modules,
    pub idle: Idle,
    pub appearance: Appearance,
    pub background: Background,
    pub notifications: Notifications,
    pub commands: Commands,
    /// Shell action ("launcher", "lock"…) to its niri keys ("Super+Space").
    /// The settings app writes them to `~/.config/niri/niri-gtk-shell.kdl`.
    pub keybindings: std::collections::BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Clock {
    /// `glib::DateTime::format` syntax (strftime-like).
    pub format: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Modules {
    /// Modules to leave out, by id ("tray", "bluetooth"…). They do not start at all.
    pub disabled: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Appearance {
    /// Background opacity of the pills, 0.0 to 1.0. Lower shows more blur.
    pub opacity: f64,
    /// Pills touch the screen edge instead of floating near it.
    pub attached: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Background {
    /// Image file. Empty: the color only.
    pub image: String,
    pub fit: Fit,
    /// Shown around and behind the image, as `#rrggbb`.
    pub color: String,
}

/// How the image fills the screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Covers the screen; the edges may be cut.
    #[default]
    Zoom,
    /// Whole image, with color bands around it.
    Fit,
    /// Fills the screen, out of proportion.
    Stretch,
    /// Natural size, smaller only when too big.
    Center,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Notifications {
    pub timeout_secs: u32,
    pub do_not_disturb: bool,
}

/// Seconds without input before each action. 0: never.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Idle {
    pub lock_after: u32,
    pub screens_off_after: u32,
}

impl Default for Idle {
    fn default() -> Self {
        Self { lock_after: 300, screens_off_after: 330 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Commands {
    pub lock: String,
}

impl Default for Clock {
    fn default() -> Self {
        Self { format: "%a %e %b  %H:%M".into() }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self { opacity: 0.6, attached: false }
    }
}

impl Default for Background {
    fn default() -> Self {
        Self { image: String::new(), fit: Fit::Zoom, color: "#241f31".into() }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        Self { timeout_secs: 5, do_not_disturb: false }
    }
}

impl Default for Commands {
    fn default() -> Self {
        Self { lock: "loginctl lock-session".into() }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
        base.join("niri-gtk-shell").join("config.toml")
    }

    /// Loads the config. A missing or broken file gives the defaults.
    pub fn load() -> Self {
        match std::fs::read_to_string(Self::path()) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|e| {
                eprintln!("config: {e}, using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).expect("config always serializes");
        // Write then rename, so the shell never reads a half-written file.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_keeps_defaults() {
        let c = Config::parse("[modules]\ndisabled = [\"tray\"]\n").unwrap();
        assert_eq!(c.modules.disabled, ["tray"]);
        assert_eq!(c.notifications, Notifications::default());
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.appearance.opacity = 0.3;
        c.background = Background { image: "/tmp/a.jxl".into(), fit: Fit::Center, color: "#ff7800".into() };
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), c);
    }
}
