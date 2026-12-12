//! CSS: a static sheet plus a small generated one for the opacity setting.

use gtk::prelude::*;
use gtk::{gdk, gio};

pub struct Style {
    base: gtk::CssProvider,
    dynamic: gtk::CssProvider,
}

impl Style {
    pub fn load() -> Self {
        let display = gdk::Display::default().expect("a display");
        let base = gtk::CssProvider::new();
        base.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(&display, &base, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dynamic = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&display, &dynamic, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        Self { base, dynamic }
    }

    /// Gallery: reads `style.css` from the source tree and reloads it on each save.
    pub fn watch_source(&self) {
        let file = gio::File::for_path(concat!(env!("CARGO_MANIFEST_DIR"), "/src/style.css"));
        let base = self.base.clone();
        let load = move |f: &gio::File| match f.load_contents(gio::Cancellable::NONE) {
            Ok((bytes, _)) => base.load_from_string(&String::from_utf8_lossy(&bytes)),
            Err(e) => eprintln!("style: {e}"),
        };
        load(&file);
        match file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
            Ok(monitor) => {
                monitor.connect_changed(move |_, f, _, event| {
                    if matches!(event, gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created) {
                        load(f);
                    }
                });
                std::mem::forget(monitor); // lives as long as the app
            }
            Err(e) => eprintln!("style: cannot watch file: {e}"),
        }
    }

    pub fn set_opacity(&self, opacity: f64) {
        let pct = (opacity.clamp(0.0, 1.0) * 100.0).round();
        self.dynamic.load_from_string(&format!(
            ":root {{ --pill-bg-color: color-mix(in srgb, var(--window-bg-color) {pct}%, transparent); }}
             .pill {{ background-color: var(--pill-bg-color); }}"
        ));
    }
}
