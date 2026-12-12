//! Light/dark mode through the GNOME `color-scheme` key.
//! The settings portal forwards it to every app, libadwaita ones included.

use crate::Observable;
use gtk::gio;
use gtk::prelude::*;
use std::rc::Rc;

const SCHEMA: &str = "org.gnome.desktop.interface";

pub struct Appearance {
    pub dark: Rc<Observable<bool>>,
    settings: Option<gio::Settings>,
}

impl Appearance {
    pub fn new() -> Rc<Self> {
        let settings = gio::SettingsSchemaSource::default()
            .filter(|_| !crate::is_fake())
            .and_then(|s| s.lookup(SCHEMA, true))
            .map(|_| gio::Settings::new(SCHEMA));
        let dark = Observable::new(false);
        if let Some(s) = &settings {
            let read = {
                let dark = dark.clone();
                move |s: &gio::Settings| dark.update(s.string("color-scheme") == "prefer-dark")
            };
            read(s);
            s.connect_changed(Some("color-scheme"), move |s, _| read(s));
        } else if !crate::is_fake() {
            eprintln!("appearance: schema {SCHEMA} is missing");
        }
        Rc::new(Self { dark, settings })
    }

    pub fn set_dark(&self, dark: bool) {
        if crate::is_fake() {
            return self.dark.update(dark);
        }
        if let Some(s) = &self.settings {
            let _ = s.set_string("color-scheme", if dark { "prefer-dark" } else { "default" });
        }
    }
}
