//! The System page: what the shell does not set itself. Each row opens its
//! panel in GNOME Settings, which works on niri for these.

use adw::prelude::*;
use nirikara_core::prefs::group;

/// Title, subtitle, icon, and the panel for `gnome-control-center`.
const PANELS: [(&str, &str, &str, &str); 6] = [
    ("Users", "Accounts, passwords and pictures", "org.gnome.Settings-users-symbolic", "system users"),
    ("Online Accounts", "Calendars, contacts and files", "org.gnome.Settings-online-accounts-symbolic", "online-accounts"),
    ("Printers", "Add and manage printers", "org.gnome.Settings-printers-symbolic", "printers"),
    ("Date & Time", "Time zone and automatic time", "org.gnome.Settings-time-symbolic", "system datetime"),
    ("Region & Language", "Language and formats", "org.gnome.Settings-region-symbolic", "system region"),
    ("Apps", "Default apps and app permissions", "org.gnome.Settings-applications-symbolic", "applications"),
];

pub fn page() -> adw::PreferencesPage {
    let rows: Vec<gtk::Widget> = PANELS
        .iter()
        .map(|&(title, subtitle, icon, panel)| {
            let row = adw::ActionRow::builder().title(title).subtitle(subtitle).use_markup(false).activatable(true).build();
            row.add_prefix(&gtk::Image::from_icon_name(icon));
            row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
            row.connect_activated(move |_| nirikara_core::cmd::open_gnome_settings(panel));
            row.upcast()
        })
        .collect();
    let page = adw::PreferencesPage::new();
    page.add(&group("In GNOME Settings", None, &rows.iter().collect::<Vec<_>>()));
    page
}
