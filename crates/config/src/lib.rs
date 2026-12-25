//! Shell configuration, shared by the shell and the settings app.
//! Stored as TOML in `$XDG_CONFIG_HOME/nirikara/config.toml`.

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
    pub privacy: Privacy,
    pub monitor: Monitor,
    pub workspaces: Workspaces,
    pub dock: Dock,
    pub launcher: Launcher,
    pub window_title: WindowTitle,
    pub night_light: NightLight,
    pub accessibility: Accessibility,
    /// Shell action ("launcher", "lock"…) to its niri keys ("Super+Space").
    /// The settings app writes them to `~/.config/niri/nirikara-binds.kdl`.
    pub keybindings: std::collections::BTreeMap<String, String>,
    /// Each plugin's own options (`[plugins.kdeconnect]`). Plugins read and write
    /// them through their API; here they only round-trip, whatever their types.
    pub plugins: std::collections::BTreeMap<String, toml::Table>,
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
    /// Solid black panes, like the islands of phones and laptops. The dock and the
    /// lower part of the open island stay glass. `always_dark` has no effect then.
    pub black: bool,
    /// Background opacity of the glass panes, 0.0 to 1.0. Lower shows more blur.
    pub opacity: f64,
    /// The island's opacity while it shows something (panels, OSD, notifications),
    /// so text stays easy to read. Never below `opacity`.
    pub opacity_open: f64,
    /// Glass panes touch the screen edge instead of floating near it.
    pub attached: bool,
    /// When attached, small curves join the glass to the screen edge.
    pub ears: bool,
    /// The shell stays dark in light style too, like GNOME Shell.
    pub always_dark: bool,
    /// A faint light and a light rim on the glass panes.
    pub glass_light: bool,
    /// Over a fullscreen window, the pointer on the top edge above the island or the
    /// tray shows the island and wings, and on the bottom edge the dock. Off, they
    /// stay under the window.
    pub fullscreen_reveal: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Background {
    pub mode: Mode,
    /// Image file. Empty: the color only.
    pub image: String,
    pub fit: Fit,
    /// Shown around and behind the image, as `#rrggbb`.
    pub color: String,
    pub generative: Generative,
    /// Blur the copy behind the workspaces in niri's overview, like GNOME.
    pub overview_blur: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The image and the color.
    #[default]
    Image,
    /// Soft moving colors, drawn by the shell.
    Generative,
}

/// What the generative background draws over its colors.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    /// A soft fold, like GNOME's "amber" wallpaper.
    #[default]
    Fold,
    /// Glass hexagons that drift and turn slowly.
    Glass,
    /// Straight glass stripes that drift slowly, like GNOME 3's "Stripes" wallpaper.
    Stripes,
    /// The user's own fragment shader, from `Generative::shader`.
    Custom,
}

/// Soft colors that slowly move, with a pattern over them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Generative {
    pub pattern: Pattern,
    /// 2 to 12 colors, as `#rrggbb`.
    pub colors: Vec<String>,
    /// The same, shown when dark style is on.
    pub colors_dark: Vec<String>,
    /// 1.0 is a slow drift; 0.0 stands still.
    pub speed: f64,
    /// Strength of the waves and the fold, 0.0 (flat) to 2.0.
    pub swirl: f64,
    /// Glass pattern: how many hexagons, 3 to 7.
    pub hexagons: u32,
    /// Glass pattern: their size, 0.5 to 1.5.
    pub size: f64,
    /// Stripes pattern: the stripes go across instead of up and down.
    pub horizontal: bool,
    /// Custom pattern: a GLSL fragment shader file. It gets the same uniforms as the built-in one.
    pub shader: String,
}

impl Default for Generative {
    fn default() -> Self {
        // GNOME's amber: yellow, orange, red, pink, blue; darker and bluer at night.
        let colors = ["#f8c825", "#f77f0c", "#e3242b", "#c051c8", "#3d82e0"];
        let colors_dark = ["#c64fcf", "#d51a25", "#2a3fb5", "#6a2ca0", "#2f6ee0"];
        Self {
            pattern: Pattern::Fold,
            colors: colors.map(String::from).to_vec(),
            colors_dark: colors_dark.map(String::from).to_vec(),
            speed: 1.0,
            swirl: 1.0,
            hexagons: 5,
            shader: String::new(),
            size: 1.0,
            horizontal: false,
        }
    }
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
    /// What the lock screen shows: "off", "count", "apps" (who sent them) or "full".
    pub lock_screen: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Privacy {
    /// While the screen is shared, notifications go to the list without a popup.
    /// A summary pops up when sharing stops.
    pub hide_popups_while_sharing: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self { hide_popups_while_sharing: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Launcher {
    /// A button at the start of the island opens the launcher.
    pub island_button: bool,
}

/// The Accessibility tile in quick settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Accessibility {
    /// Show the tile even when no option is on. Without it, the tile shows
    /// only while the screen reader, large text or high contrast is on.
    pub always_show: bool,
}

/// The title of the window in view, in the top-left wing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WindowTitle {
    /// The longest title shown, in characters. Longer ones end with an ellipsis.
    pub max_length: u32,
    /// The app's icon before the title.
    pub icon: bool,
}

impl Default for WindowTitle {
    fn default() -> Self {
        Self { max_length: 40, icon: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Workspaces {
    /// Scrolling over the workspaces wing switches workspace.
    pub scroll: bool,
    /// Like the dock's `hide`, at the left edge.
    pub hide: String,
}

impl Default for Workspaces {
    fn default() -> Self {
        Self { scroll: true, hide: "intellihide".into() }
    }
}

/// The dock at the bottom of the screen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Dock {
    /// "intellihide": hidden while a window of the screen has the focus (and is under
    /// it, when niri gives its place); "autohide": hidden until the pointer reaches the
    /// bottom edge; "never": always shown, windows stay clear of it.
    pub hide: String,
    /// Icon size, in pixels.
    pub icon_size: u32,
    /// Pinned apps (desktop file ids). Used only without GNOME Shell: with it,
    /// the dock shares GNOME's favorite apps.
    pub pinned: Vec<String>,
}

impl Default for Dock {
    fn default() -> Self {
        let pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop", "org.gnome.Console.desktop"];
        Self { hide: "intellihide".into(), icon_size: 40, pinned: pinned.map(String::from).to_vec() }
    }
}

/// Night Light: warm colors on every screen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct NightLight {
    /// The screens are warm now. The quick settings tile turns it on and off;
    /// with a schedule, the shell also does at the start and the end.
    pub on: bool,
    /// The color temperature, in kelvin. Lower is warmer.
    pub temperature: u32,
    pub schedule: Schedule,
    /// With `Schedule::Times`: minutes after midnight, local time.
    pub from: u32,
    pub to: u32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Schedule {
    /// Only the tile turns it on and off.
    #[default]
    Manual,
    /// On at sunset, off at sunrise, at the time zone's place.
    Sunset,
    /// On at `from`, off at `to`.
    Times,
}

impl Default for NightLight {
    fn default() -> Self {
        // GNOME's defaults.
        Self { on: false, temperature: 2700, schedule: Schedule::Manual, from: 20 * 60, to: 6 * 60 }
    }
}

/// The system monitor's alerts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Monitor {
    /// An app above `limit` % of the whole CPU for `minutes`.
    pub app_cpu: Alert,
    /// Memory used above `limit` %.
    pub memory: Alert,
    /// The CPU slows down because of heat. When it does not tell, the CPU
    /// above `limit` °C.
    pub temperature: Alert,
    /// Less than `limit` GB free in the home folder's disk, or in `/`.
    pub disk: Alert,
    /// Apps never warned about ("Don't warn about this app again").
    pub ignored_apps: Vec<String>,
    /// The app the Monitor page's link opens: a .desktop id. Empty: the first
    /// one installed of Resources, Mission Center and GNOME System Monitor.
    pub app: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Alert {
    pub on: bool,
    pub limit: f64,
    /// How long it must last before the alert shows.
    pub minutes: u32,
}

impl Default for Alert {
    fn default() -> Self {
        Self { on: true, limit: 90.0, minutes: 0 }
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            app_cpu: Alert { minutes: 2, ..Alert::default() },
            memory: Alert::default(),
            temperature: Alert { limit: 95.0, minutes: 1, ..Alert::default() },
            disk: Alert { limit: 5.0, ..Alert::default() },
            ignored_apps: Vec::new(),
            app: String::new(),
        }
    }
}

/// Seconds without input before each action. 0: never.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Idle {
    pub lock_after: u32,
    pub screens_off_after: u32,
    /// Like GNOME's lock delay: after `lock_after`, the screens dim,
    /// and locks only if no input comes within this time. A manual lock has none.
    pub lock_grace: u32,
}

impl Default for Idle {
    fn default() -> Self {
        Self { lock_after: 300, screens_off_after: 330, lock_grace: 5 }
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self { format: "%a %e %b  %H:%M".into() }
    }
}

impl Appearance {
    /// The shell is dark in light style too. Black panes always need light text.
    pub fn stays_dark(&self) -> bool {
        self.black || self.always_dark
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            black: false,
            opacity: 0.35,
            opacity_open: 0.6,
            attached: false,
            ears: true,
            always_dark: true,
            glass_light: true,
            fullscreen_reveal: true,
        }
    }
}

impl Default for Background {
    fn default() -> Self {
        Self {
            mode: Mode::Image,
            image: String::new(),
            fit: Fit::Zoom,
            color: "#241f31".into(),
            generative: Generative::default(),
            overview_blur: true,
        }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        Self { timeout_secs: 5, do_not_disturb: false, lock_screen: "count".into() }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
        base.join("nirikara").join("config.toml")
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
    fn removed_keys_are_ignored() {
        // `[commands] lock` was removed: old config files must still load.
        let c = Config::parse("[commands]\nlock = \"swaylock\"\n").unwrap();
        assert_eq!(c, Config::default());
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.appearance.black = true;
        c.appearance.opacity = 0.3;
        c.appearance.opacity_open = 0.9;
        c.appearance.always_dark = false;
        c.appearance.glass_light = false;
        c.appearance.ears = false;
        c.background = Background {
            mode: Mode::Generative,
            image: "/tmp/a.jxl".into(),
            fit: Fit::Center,
            color: "#ff7800".into(),
            generative: Generative {
                pattern: Pattern::Glass,
                colors: vec!["#000000".into(), "#ffffff".into()],
                colors_dark: vec!["#111111".into(), "#222222".into()],
                speed: 0.5,
                swirl: 1.5,
                hexagons: 3,
                size: 0.8,
                horizontal: true,
                shader: "/tmp/a.frag".into(),
            },
            overview_blur: false,
        };
        let mut kdeconnect = toml::Table::new();
        kdeconnect.insert("island".into(), "always".into());
        c.plugins.insert("kdeconnect".into(), kdeconnect);
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), c);
    }
}
