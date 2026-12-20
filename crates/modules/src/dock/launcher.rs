//! Badges and progress that apps send through `com.canonical.Unity.LauncherEntry`
//! (Firefox downloads, Telegram, Nautilus copies…). Apps broadcast an `Update`
//! signal on the session bus. Some apps (darktable) send it only to
//! `com.canonical.Unity`, so the shell also owns that name.

use gtk::glib::Variant;
use gtk::{gio, glib};
use nirikara_core::Observable;
use std::collections::HashMap;
use std::rc::Rc;

/// What one app shows on its icon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Badge {
    /// The bus name that sent it: when it leaves the bus, the badge goes.
    pub sender: String,
    pub count: i64,
    pub count_visible: bool,
    /// From 0 to 1.
    pub progress: f64,
    pub progress_visible: bool,
}

impl Badge {
    /// The count to show, if any.
    pub fn count(&self) -> Option<i64> {
        (self.count_visible && self.count > 0).then_some(self.count)
    }

    /// The progress to show, if any.
    pub fn progress(&self) -> Option<f64> {
        self.progress_visible.then_some(self.progress.clamp(0.0, 1.0))
    }
}

/// Each app's badge, by desktop file id (`firefox.desktop`).
pub type Badges = HashMap<String, Badge>;

/// The text of a count: "99+" above 99.
pub fn count_text(count: i64) -> String {
    if count > 99 { "99+".to_string() } else { count.to_string() }
}

/// Listens to the apps' updates. Does nothing in the gallery.
pub fn listen(badges: &Rc<Observable<Badges>>) {
    if nirikara_core::is_fake() {
        return;
    }
    let badges = badges.clone();
    nirikara_core::spawn(async move {
        let bus = match gio::bus_get_future(gio::BusType::Session).await {
            Ok(bus) => bus,
            Err(e) => return eprintln!("dock: no session bus: {e}"),
        };
        let flags = gio::DBusSignalFlags::NONE;
        let b = badges.clone();
        let update = bus.subscribe_to_signal(None, Some("com.canonical.Unity.LauncherEntry"), Some("Update"), None, None, flags, move |s| {
            let mut all = b.get();
            if apply(&mut all, s.sender_name, s.parameters) {
                b.update(all);
            }
        });
        // An app that quits or crashes sends nothing more: forget its badges.
        let b = badges.clone();
        let gone = bus.subscribe_to_signal(
            Some("org.freedesktop.DBus"),
            Some("org.freedesktop.DBus"),
            Some("NameOwnerChanged"),
            Some("/org/freedesktop/DBus"),
            None,
            flags,
            move |s| {
                let Some((name, _, new)) = s.parameters.get::<(String, String, String)>() else { return };
                if new.is_empty() {
                    let mut all = b.get();
                    all.retain(|_, badge| badge.sender != name);
                    b.update(all);
                }
            },
        );
        // Signals sent to `com.canonical.Unity` only reach the owner of that name.
        // Do not take it from another dock that already owns it.
        let flags = gio::BusNameOwnerFlags::NONE;
        let owner = gio::bus_own_name_on_connection(&bus, "com.canonical.Unity", flags, |_, _| {}, |_, _| {});
        nirikara_core::on_drop(move || {
            drop((update, gone));
            gio::bus_unown_name(owner);
        });
    });
}

/// Applies one `Update(s app_uri, a{sv} props)`. Returns false when it is not one.
fn apply(all: &mut Badges, sender: &str, params: &Variant) -> bool {
    let Some((uri, props)) = params.get::<(String, glib::VariantDict)>() else { return false };
    let Some(id) = uri.strip_prefix("application://").filter(|id| !id.is_empty()) else { return false };
    let mut badge = all.remove(id).unwrap_or_default();
    badge.sender = sender.to_string();
    if let Some(count) = props.lookup::<i64>("count").ok().flatten() {
        badge.count = count;
    }
    if let Some(on) = props.lookup::<bool>("count-visible").ok().flatten() {
        badge.count_visible = on;
    }
    if let Some(progress) = props.lookup::<f64>("progress").ok().flatten() {
        badge.progress = progress;
    }
    if let Some(on) = props.lookup::<bool>("progress-visible").ok().flatten() {
        badge.progress_visible = on;
    }
    // Keep hidden values too: a later update may only turn them on.
    all.insert(id.to_string(), badge);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::prelude::*;

    fn update(all: &mut Badges, uri: &str, props: &[(&str, Variant)]) -> bool {
        let dict = glib::VariantDict::new(None);
        for (k, v) in props {
            dict.insert_value(k, v);
        }
        apply(all, ":1.5", &Variant::tuple_from_iter([uri.to_variant(), dict.end()]))
    }

    #[test]
    fn updates_set_and_clear_badges() {
        let mut all = Badges::new();
        assert!(update(&mut all, "application://firefox.desktop", &[("count", 3i64.to_variant()), ("count-visible", true.to_variant())]));
        assert_eq!(all["firefox.desktop"].count(), Some(3));
        assert_eq!(all["firefox.desktop"].progress(), None);
        // A later update keeps what it does not change.
        update(&mut all, "application://firefox.desktop", &[("progress", 0.5f64.to_variant()), ("progress-visible", true.to_variant())]);
        assert_eq!(all["firefox.desktop"].count(), Some(3));
        assert_eq!(all["firefox.desktop"].progress(), Some(0.5));
        update(&mut all, "application://firefox.desktop", &[("count-visible", false.to_variant())]);
        update(&mut all, "application://firefox.desktop", &[("progress-visible", false.to_variant())]);
        assert_eq!(all["firefox.desktop"].count(), None);
        assert_eq!(all["firefox.desktop"].progress(), None);
        // The count comes back when the app shows it again.
        update(&mut all, "application://firefox.desktop", &[("count-visible", true.to_variant())]);
        assert_eq!(all["firefox.desktop"].count(), Some(3));
        // The count and its visibility can come in two updates.
        update(&mut all, "application://telegram.desktop", &[("count", 5i64.to_variant())]);
        update(&mut all, "application://telegram.desktop", &[("count-visible", true.to_variant())]);
        assert_eq!(all["telegram.desktop"].count(), Some(5));
        // Not an app.
        let before = all.clone();
        assert!(!update(&mut all, "file:///tmp/x", &[("count", 1i64.to_variant()), ("count-visible", true.to_variant())]));
        assert_eq!(all, before);
    }

    #[test]
    fn large_counts_are_cut() {
        assert_eq!(count_text(7), "7");
        assert_eq!(count_text(99), "99");
        assert_eq!(count_text(100), "99+");
    }
}
