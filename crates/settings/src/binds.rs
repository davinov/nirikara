//! The shell's keybindings, as a niri config file. niri reads binds, not the
//! shell, so the settings app writes them to `~/.config/niri/nirikara-binds.kdl`,
//! which the user includes from their `config.kdl`.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub type Action = (&'static str, &'static str, Option<&'static str>, &'static str, &'static [&'static str]);

/// (action, title, module, default keys, command). The module is the one that
/// owns the action; `None` is the shell itself. An empty default means none.
/// Shell pages go through `gapplication action` (about 10 ms).
pub const ACTIONS: &[Action] = &[
    ("launcher", "App Launcher", Some("launcher"), "Mod+Space", &["gapplication", "action", "dev.nirikara.Shell", "launcher"]),
    ("clipboard", "Clipboard History", Some("clipboard"), "Mod+V", &["gapplication", "action", "dev.nirikara.Shell", "clipboard"]),
    ("emoji", "Emoji Picker", Some("emoji"), "Mod+Period", &["gapplication", "action", "dev.nirikara.Shell", "emoji"]),
    ("passwords", "Type a Login", Some("plugin.passwords"), "Mod+P", &["gapplication", "action", "dev.nirikara.Shell", "plugin.passwords"]),
    ("quick-settings", "Quick Settings", None, "Mod+S", &["gapplication", "action", "dev.nirikara.Shell", "quick-settings"]),
    ("calendar", "Calendar and Notifications", Some("notifications"), "Mod+N", &["gapplication", "action", "dev.nirikara.Shell", "calendar"]),
    // niri's own screenshot binds (Print) already cover most of it.
    ("screenshots", "Screenshots", Some("screenshots"), "", &["gapplication", "action", "dev.nirikara.Shell", "screenshots"]),
    // No default: it needs a second output, and the keys are for you to pick.
    ("mirror", "Mirror an Output", Some("mirror"), "", &["gapplication", "action", "dev.nirikara.Shell", "mirror"]),
    ("monitor", "System Monitor", Some("monitor"), "Ctrl+Shift+Escape", &["gapplication", "action", "dev.nirikara.Shell", "monitor"]),
    // No default: niri's own config binds Mod+Escape (keyboard shortcuts inhibit).
    ("power-menu", "Power Menu", Some("power"), "", &["gapplication", "action", "dev.nirikara.Shell", "power-menu"]),
    // Through logind, so it locks with whichever shell runs.
    ("lock", "Lock Screen", Some("lock"), "Mod+L", &["loginctl", "lock-session"]),
    ("settings", "Shell Settings", None, "Mod+Comma", &["nirikara-settings"]),
    // Like GNOME: the keyboard goes to the island, then each bar, then back.
    ("focus-shell", "Move Focus to the Shell", None, "Ctrl+Alt+Tab", &["gapplication", "action", "dev.nirikara.Shell", "focus-shell"]),
    // Media keys. Volume goes straight to PipeWire, so it works even while the
    // shell restarts; the sound module still shows the popup.
    ("volume-up", "Volume Up", Some("sound"), "XF86AudioRaiseVolume", &["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"]),
    ("volume-down", "Volume Down", Some("sound"), "XF86AudioLowerVolume", &["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"]),
    ("volume-mute", "Mute", Some("sound"), "XF86AudioMute", &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
    ("mic-mute", "Mute Microphone", Some("sound"), "XF86AudioMicMute", &["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
    ("brightness-up", "Brightness Up", Some("brightness"), "XF86MonBrightnessUp", &["gapplication", "action", "dev.nirikara.Shell", "brightness-up"]),
    ("brightness-down", "Brightness Down", Some("brightness"), "XF86MonBrightnessDown", &["gapplication", "action", "dev.nirikara.Shell", "brightness-down"]),
    ("media-play-pause", "Play or Pause", Some("media"), "XF86AudioPlay", &["gapplication", "action", "dev.nirikara.Shell", "media-play-pause"]),
    ("media-next", "Next Track", Some("media"), "XF86AudioNext", &["gapplication", "action", "dev.nirikara.Shell", "media-next"]),
    ("media-previous", "Previous Track", Some("media"), "XF86AudioPrev", &["gapplication", "action", "dev.nirikara.Shell", "media-previous"]),
];

/// A media key (volume, brightness, play): it also works on the lock screen.
pub fn is_media_key(keys: &str) -> bool {
    keys.starts_with("XF86")
}

/// The keys of action `id`: the user's choice, else the default. `None` when
/// it has none. The config stores an empty string for a shortcut turned off.
pub fn keys(binds: &BTreeMap<String, String>, id: &str) -> Option<String> {
    let default = ACTIONS.iter().find(|a| a.0 == id).map_or("", |a| a.3);
    let keys = binds.get(id).map_or(default, String::as_str);
    (!keys.is_empty()).then(|| keys.to_string())
}

/// niri's `Mod` for Super: Super on a TTY, Alt in a nested window.
fn as_mod(keys: &str) -> String {
    let parts: Vec<&str> = keys.split('+').map(|k| if k.eq_ignore_ascii_case("super") || k.eq_ignore_ascii_case("win") { "Mod" } else { k }).collect();
    parts.join("+")
}

/// Not `nirikara.kdl`: that name is for the layer rules from `contrib/niri.kdl`.
pub const FILE_NAME: &str = "nirikara-binds.kdl";

pub fn path() -> PathBuf {
    niri_dir().join(FILE_NAME)
}

pub fn niri_dir() -> PathBuf {
    gtk::glib::user_config_dir().join("niri")
}

/// Keys as niri writes them: names joined by `+`. Checked because they go into KDL.
pub fn valid(keys: &str) -> bool {
    !keys.is_empty()
        && keys.split('+').all(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The file's text. Unknown actions, invalid keys and the actions of modules
/// that are off (`disabled`) are left out, so their keys stay free.
pub fn render(binds: &BTreeMap<String, String>, disabled: &[String]) -> String {
    let mut out = String::from(
        "// Written by nirikara-settings (Keyboard page). Changes made here are lost.\n\
         // Include it at the end of config.kdl: include optional=true \"nirikara-binds.kdl\"\nbinds {\n",
    );
    for (id, title, module, _, cmd) in ACTIONS {
        if module.is_some_and(|m| disabled.iter().any(|d| d == m)) {
            continue;
        }
        let Some(keys) = keys(binds, id).filter(|k| valid(k)).map(|k| as_mod(&k)) else { continue };
        let args: Vec<String> = cmd.iter().map(|a| format!("\"{a}\"")).collect();
        let locked = if is_media_key(&keys) { " allow-when-locked=true" } else { "" };
        out += &format!("    {keys}{locked} hotkey-overlay-title=\"{title}\" {{ spawn {}; }}\n", args.join(" "));
    }
    out + "}\n"
}

/// Writes the file if niri accepts it. Returns niri's error otherwise.
pub fn write(binds: &BTreeMap<String, String>, disabled: &[String]) -> Result<(), String> {
    let path = path();
    let text = render(binds, disabled);
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let new = path.with_extension("kdl.new");
    std::fs::create_dir_all(niri_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&new, text).map_err(|e| e.to_string())?;
    let check = std::process::Command::new("niri").args(["validate", "-c"]).arg(&new).output();
    match check {
        Ok(out) if out.status.success() => std::fs::rename(&new, &path).map_err(|e| e.to_string()),
        Ok(out) => {
            let _ = std::fs::remove_file(&new);
            Err(last_error(&String::from_utf8_lossy(&out.stderr)))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&new);
            Err(format!("niri: {e}"))
        }
    }
}

fn last_error(log: &str) -> String {
    log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("niri refused the binds").trim().to_string()
}

/// The niri config files besides ours: config.kdl and the files it includes.
fn user_files() -> Vec<(String, String)> {
    let dir = niri_dir();
    let mut files = Vec::new();
    let Ok(main) = std::fs::read_to_string(dir.join("config.kdl")) else { return files };
    for line in main.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("include")
            && let Some(name) = rest.split('"').nth(1)
            && name != FILE_NAME
            && let Ok(text) = std::fs::read_to_string(dir.join(name))
        {
            files.push((name.to_string(), text));
        }
    }
    files.insert(0, ("config.kdl".to_string(), main));
    files
}

/// Whether config.kdl includes our file.
pub fn included() -> bool {
    user_files()
        .first()
        .is_some_and(|(_, main)| main.lines().any(|l| l.trim_start().starts_with("include") && l.contains(FILE_NAME)))
}

/// Keys bound in the user's niri files, lowercase, to the file that binds them.
pub fn taken() -> BTreeMap<String, String> {
    let mut taken = BTreeMap::new();
    for (name, text) in user_files() {
        for line in text.lines() {
            let first = line.trim().split([' ', '{']).next().unwrap_or("");
            if first.contains('+') && valid(first) && !line.trim_start().starts_with("//") {
                taken.entry(normalize(first)).or_insert(name.clone());
            }
        }
    }
    taken
}

/// Lowercase, `Mod` as `Super` (niri's Mod is Super outside a nested session),
/// modifiers sorted, so equal shortcuts compare equal.
pub fn normalize(keys: &str) -> String {
    let mut parts: Vec<String> = keys.split('+').map(|k| k.to_lowercase()).collect();
    let key = parts.pop().unwrap_or_default();
    for p in &mut parts {
        if p == "mod" || p == "win" {
            *p = "super".into();
        } else if p == "control" {
            *p = "ctrl".into();
        }
    }
    parts.sort();
    parts.push(key);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_known_actions_with_valid_keys() {
        let binds = BTreeMap::from([
            ("launcher".to_string(), "Super+Space".to_string()),
            ("lock".to_string(), "Super+Alt+L".to_string()),
            ("clipboard".to_string(), "Super+\"; spawn \"rm".to_string()),
            ("unknown".to_string(), "Super+U".to_string()),
        ]);
        let kdl = render(&binds, &[]);
        assert!(kdl.contains(
            "Mod+Space hotkey-overlay-title=\"App Launcher\" { spawn \"gapplication\" \"action\" \"dev.nirikara.Shell\" \"launcher\"; }"
        ));
        assert!(kdl.contains("Mod+Alt+L hotkey-overlay-title=\"Lock Screen\" { spawn \"loginctl\" \"lock-session\"; }"));
        assert!(!kdl.contains("rm"));
        assert!(!kdl.contains("Mod+U"));
        // Not set: the default. The broken clipboard keys are left out, not replaced.
        assert!(kdl.contains("Mod+S hotkey-overlay-title=\"Quick Settings\""));
        assert!(!kdl.contains("\"Clipboard History\""));
        assert!(kdl.contains("XF86AudioMute allow-when-locked=true hotkey-overlay-title=\"Mute\""));
        assert!(!kdl.contains("Mod+L allow-when-locked"));
    }

    #[test]
    fn leaves_out_modules_that_are_off() {
        let binds = BTreeMap::from([
            ("launcher".to_string(), "Super+Space".to_string()),
            ("quick-settings".to_string(), "Super+S".to_string()),
        ]);
        let kdl = render(&binds, &["launcher".to_string()]);
        assert!(!kdl.contains("Mod+Space"));
        assert!(kdl.contains("Mod+S "));
    }

    #[test]
    fn empty_turns_a_default_off() {
        let binds = BTreeMap::from([("lock".to_string(), String::new())]);
        assert_eq!(keys(&binds, "lock"), None);
        assert_eq!(keys(&binds, "launcher").as_deref(), Some("Mod+Space"));
        assert_eq!(keys(&binds, "screenshots"), None);
    }

    #[test]
    fn normalizes_shortcuts() {
        assert_eq!(normalize("Mod+Shift+V"), normalize("shift+super+v"));
        assert_ne!(normalize("Mod+V"), normalize("Alt+V"));
    }
}
