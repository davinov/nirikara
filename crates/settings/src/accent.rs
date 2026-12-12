//! Accent color picker, like GNOME Settings. It sets the GNOME
//! `accent-color` key; the settings portal passes it to libadwaita apps.

use adw::prelude::*;
use gtk::gio;

/// GNOME's accent presets and their libadwaita colors.
const PRESETS: [(&str, &str); 9] = [
    ("blue", "#3584e4"),
    ("teal", "#2190a4"),
    ("green", "#3a944a"),
    ("yellow", "#c88800"),
    ("orange", "#ed5b00"),
    ("red", "#e62d42"),
    ("pink", "#d56199"),
    ("purple", "#9141ac"),
    ("slate", "#6f8396"),
];

fn load_css() {
    let mut css = String::from(
        ".accent-swatch { min-width: 32px; min-height: 32px; padding: 0; border-radius: 99px; }
         .accent-swatch:checked { box-shadow: 0 0 0 3px var(--window-bg-color), 0 0 0 5px currentColor; }
         .accent-swatch image { color: white; }",
    );
    for (name, color) in PRESETS {
        css.push_str(&format!(".accent-{name} {{ background: {color}; }}"));
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("a display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

pub fn group(settings: &gio::Settings) -> adw::PreferencesGroup {
    load_css();
    let current = settings.string("accent-color");
    let row = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).margin_top(6).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (name, _) in PRESETS {
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        let button = gtk::ToggleButton::builder()
            .css_classes(["accent-swatch", &format!("accent-{name}")])
            .tooltip_text(name)
            .child(&check)
            .active(current == name)
            .build();
        check.set_visible(button.is_active());
        // Same group: the buttons act like radio buttons.
        button.set_group(first.as_ref());
        first.get_or_insert(button.clone());
        let settings = settings.clone();
        button.connect_toggled(move |b| {
            check.set_visible(b.is_active());
            if b.is_active() {
                let _ = settings.set_string("accent-color", name);
            }
        });
        row.append(&button);
    }
    let group = adw::PreferencesGroup::builder().title("Accent Color").build();
    group.add(&row);
    group
}
