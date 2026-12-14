//! The dock's apps: pinned ones, then running ones, with their windows.

use gtk::gio;
use gtk::prelude::*;
use nirikara_core::Observable;
use nirikara_core::niri::Win;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// An icon's key, window count, focus and pin.
pub type Look = (String, usize, bool, bool);

/// One dock icon.
#[derive(Clone)]
pub struct Item {
    /// The desktop file id, or `window:<app id>` for a window without one.
    pub key: String,
    pub app: Option<gio::AppInfo>,
    pub pinned: bool,
    /// Its windows, oldest first.
    pub windows: Vec<Win>,
}

impl Item {
    pub fn focused(&self) -> bool {
        self.windows.iter().any(|w| w.is_focused)
    }

    pub fn name(&self) -> String {
        match &self.app {
            Some(a) => a.name().to_string(),
            None => self.key.trim_start_matches("window:").to_string(),
        }
    }

    /// What a change of the dock's look depends on.
    pub fn look(&self) -> Look {
        (self.key.clone(), self.windows.len(), self.focused(), self.pinned)
    }
}

/// Finds the desktop app of a window's app id. Results are kept until apps are
/// installed or removed: the full scan is slow.
pub struct Finder {
    cache: RefCell<HashMap<String, Option<gio::AppInfo>>>,
    /// Set when apps are installed, removed or updated.
    pub changed: Rc<Observable<()>>,
    // GIO only sends `changed` while someone holds the monitor.
    _monitor: gio::AppInfoMonitor,
}

impl Finder {
    pub fn new() -> Rc<Self> {
        let finder = Rc::new(Finder { cache: RefCell::default(), changed: Observable::new(()), _monitor: gio::AppInfoMonitor::get() });
        let f = Rc::downgrade(&finder);
        finder._monitor.connect_changed(move |_| {
            if let Some(f) = f.upgrade() {
                f.cache.borrow_mut().clear();
                f.changed.set(());
            }
        });
        finder
    }

    fn cached(&self, key: String, find: impl FnOnce() -> Option<gio::AppInfo>) -> Option<gio::AppInfo> {
        if let Some(found) = self.cache.borrow().get(&key) {
            return found.clone();
        }
        let found = find();
        self.cache.borrow_mut().insert(key, found.clone());
        found
    }

    /// The pinned app of a desktop file id.
    pub fn desktop(&self, id: &str) -> Option<gio::AppInfo> {
        self.cached(format!("desktop:{id}"), || gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(id)))
    }

    pub fn find(&self, app_id: &str) -> Option<gio::AppInfo> {
        self.cached(app_id.to_string(), || {
            let all = gio::AppInfo::all();
            let id = |a: &gio::AppInfo| a.id().map(|s| s.to_string()).unwrap_or_default();
            all.iter()
                .find(|a| matches(&id(a), None, app_id))
                .or_else(|| all.iter().find(|a| matches(&id(a), wm_class(&id(a)).as_deref(), app_id)))
                .cloned()
        })
    }
}

/// A desktop file, read from the XDG data folders.
fn desktop_file(desktop_id: &str) -> Option<gtk::glib::KeyFile> {
    let dirs = std::iter::once(gtk::glib::user_data_dir()).chain(gtk::glib::system_data_dirs());
    let path = dirs.map(|d| d.join("applications").join(desktop_id)).find(|p| p.exists())?;
    let file = gtk::glib::KeyFile::new();
    file.load_from_file(path, gtk::glib::KeyFileFlags::NONE).ok()?;
    Some(file)
}

fn wm_class(desktop_id: &str) -> Option<String> {
    desktop_file(desktop_id)?.string("Desktop Entry", "StartupWMClass").ok().map(|s| s.to_string())
}

/// The app's own actions ("New Private Window"): (name, app that runs it).
pub fn actions(desktop_id: &str) -> Vec<(String, gio::AppInfo)> {
    let Some(file) = desktop_file(desktop_id) else { return vec![] };
    let ids = file.string_list("Desktop Entry", "Actions").unwrap_or_default();
    ids.iter()
        .filter_map(|id| {
            let group = format!("Desktop Action {id}");
            let name = file.locale_string(&group, "Name", None).ok()?;
            let exec = file.string(&group, "Exec").ok()?;
            // Field codes (%u, %F…) stand for files and URLs: there are none here.
            let command: Vec<&str> = exec.split_whitespace().filter(|w| !w.starts_with('%')).collect();
            let app = gio::AppInfo::create_from_commandline(command.join(" "), Some(&name), gio::AppInfoCreateFlags::NONE).ok()?;
            Some((name.to_string(), app))
        })
        .collect()
}

/// `pins` with `dragged` moved next to `target` (before it, or after it), pinned if
/// it was not. Dropped on an app that is not pinned, it goes to the end of the pins.
pub fn move_pin(pins: &[String], dragged: &str, target: &str, after: bool) -> Vec<String> {
    let mut pins: Vec<String> = pins.iter().filter(|p| *p != dragged).cloned().collect();
    let at = pins.iter().position(|p| p == target).map_or(pins.len(), |i| i + usize::from(after));
    pins.insert(at, dragged.to_string());
    pins
}

/// Whether a window's app id belongs to a desktop file: same name (any case),
/// its StartupWMClass, or its last part ("nautilus" for org.gnome.Nautilus).
pub fn matches(desktop_id: &str, wm_class: Option<&str>, app_id: &str) -> bool {
    let id = desktop_id.trim_end_matches(".desktop");
    id.eq_ignore_ascii_case(app_id)
        || wm_class.is_some_and(|c| c.eq_ignore_ascii_case(app_id))
        || id.rsplit('.').next().is_some_and(|last| last.eq_ignore_ascii_case(app_id))
}

/// Pinned apps first (in their order), then the other running apps, by first window.
pub fn items(pinned: &[String], windows: &[Win], finder: &Finder) -> Vec<Item> {
    let mut items: Vec<Item> = pinned
        .iter()
        .filter_map(|id| finder.desktop(id).map(|app| Item { key: id.clone(), app: Some(app), pinned: true, windows: vec![] }))
        .collect();
    for w in windows {
        let app_id = w.app_id.clone().unwrap_or_default();
        let app = finder.find(&app_id);
        let key = match &app {
            Some(a) => a.id().map(|s| s.to_string()).unwrap_or_default(),
            None => format!("window:{app_id}"),
        };
        match items.iter_mut().find(|i| i.key == key) {
            Some(i) => i.windows.push(w.clone()),
            None => items.push(Item { key, app, pinned: false, windows: vec![w.clone()] }),
        }
    }
    items
}

/// The window a click focuses: the most recent one, or the next one (by age)
/// when one of the app's windows has the focus already.
pub fn next_window(windows: &[Win]) -> Option<&Win> {
    match windows.iter().position(|w| w.is_focused) {
        Some(i) => windows.get((i + 1) % windows.len()),
        None => windows.iter().max_by_key(|w| w.focused_at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_app_ids_match_desktop_files() {
        assert!(matches("org.gnome.Nautilus.desktop", None, "org.gnome.Nautilus"));
        assert!(matches("slack.desktop", None, "Slack"));
        assert!(matches("org.gnome.Nautilus.desktop", None, "nautilus"));
        assert!(matches("code-oss.desktop", Some("Code"), "code"));
        assert!(!matches("org.gnome.Console.desktop", None, "firefox"));
    }

    #[test]
    fn drops_reorder_pins() {
        let pins = ["a", "b", "c"].map(String::from);
        assert_eq!(move_pin(&pins, "c", "a", false), ["c", "a", "b"]);
        assert_eq!(move_pin(&pins, "a", "b", true), ["b", "a", "c"]);
        assert_eq!(move_pin(&pins, "a", "c", true), ["b", "c", "a"]);
        // A running app dropped among the pins is pinned there.
        assert_eq!(move_pin(&pins, "x", "b", false), ["a", "x", "b", "c"]);
        assert_eq!(move_pin(&pins, "x", "y", false), ["a", "b", "c", "x"]);
    }

    #[test]
    fn a_click_cycles_through_windows() {
        let w = |id, focused, at| Win { id, is_focused: focused, focused_at: Some((at, 0)), ..Default::default() };
        // Not focused: the most recent one.
        assert_eq!(next_window(&[w(1, false, 5), w(2, false, 9), w(3, false, 1)]).map(|w| w.id), Some(2));
        // Focused: the next one, then back to the first.
        assert_eq!(next_window(&[w(1, false, 5), w(2, true, 9), w(3, false, 1)]).map(|w| w.id), Some(3));
        assert_eq!(next_window(&[w(1, false, 5), w(2, false, 1), w(3, true, 9)]).map(|w| w.id), Some(1));
        assert!(next_window(&[]).is_none());
    }
}
