//! Fonts and text size, stored in the GNOME keys, like GNOME Tweaks.
//! The settings portal passes them to GTK apps, the shell included.

use adw::prelude::*;
use gtk::{gio, pango};

/// A row with a font picker bound to one GNOME font key.
fn font_row(settings: &gio::Settings, title: &str, key: &'static str) -> adw::ActionRow {
    let button = gtk::FontDialogButton::builder()
        .dialog(&gtk::FontDialog::builder().title(title).build())
        .font_desc(&pango::FontDescription::from_string(&settings.string(key)))
        .valign(gtk::Align::Center)
        .build();
    let s = settings.clone();
    button.connect_font_desc_notify(move |b| {
        if let Some(desc) = b.font_desc() {
            let _ = s.set_string(key, &desc.to_str());
        }
    });
    let row = adw::ActionRow::builder().title(title).activatable_widget(&button).build();
    row.add_suffix(&button);
    row
}

pub fn group(settings: &gio::Settings) -> adw::PreferencesGroup {
    let group =
        adw::PreferencesGroup::builder().title("Fonts").description("Shared with GNOME and every GTK app").build();
    group.add(&font_row(settings, "Interface Text", "font-name"));
    group.add(&font_row(settings, "Document Text", "document-font-name"));
    group.add(&font_row(settings, "Monospace Text", "monospace-font-name"));

    let scaling = adw::SpinRow::with_range(0.5, 3.0, 0.05);
    scaling.set_title("Size");
    scaling.set_subtitle("Text scaling factor");
    scaling.set_digits(2);
    scaling.set_value(settings.double("text-scaling-factor"));
    let s = settings.clone();
    scaling.connect_value_notify(move |r| {
        let _ = s.set_double("text-scaling-factor", r.value());
    });
    group.add(&scaling);
    group
}
