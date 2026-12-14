//! CSS: the core sheet, one sheet per module, and a small generated one
//! for the opacity setting.

use crate::module::Css;
use gtk::prelude::*;
use gtk::{gdk, gio};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Style {
    /// Each sheet with its source file, for the gallery's live reload.
    sheets: Rc<RefCell<Vec<(gtk::CssProvider, &'static str)>>>,
    dynamic: gtk::CssProvider,
}

fn display() -> gdk::Display {
    gdk::Display::default().expect("a display")
}

impl Style {
    pub fn load() -> Self {
        let dynamic = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&display(), &dynamic, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
        let this = Self { sheets: Rc::default(), dynamic };
        this.add(&crate::css!("style.css"));
        let ears = gtk::CssProvider::new();
        ears.load_from_string(&crate::layer::ears_css());
        gtk::style_context_add_provider_for_display(&display(), &ears, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        this
    }

    pub fn add(&self, css: &Css) {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(css.text);
        gtk::style_context_add_provider_for_display(&display(), &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        self.sheets.borrow_mut().push((provider.clone(), css.path));
        // A module's sheet goes away when the module stops.
        let sheets = Rc::downgrade(&self.sheets);
        crate::on_drop(move || {
            gtk::style_context_remove_provider_for_display(&display(), &provider);
            if let Some(s) = sheets.upgrade() {
                s.borrow_mut().retain(|(p, _)| *p != provider);
            }
        });
    }

    /// Gallery: reads each sheet from the source tree and reloads it on each save.
    pub fn watch_source(&self) {
        for (provider, path) in self.sheets.borrow().iter() {
            let file = gio::File::for_path(path);
            let provider = provider.clone();
            let load = move |f: &gio::File| match f.load_contents(gio::Cancellable::NONE) {
                Ok((bytes, _)) => provider.load_from_string(&String::from_utf8_lossy(&bytes)),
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
                Err(e) => eprintln!("style: cannot watch {path}: {e}"),
            }
        }
    }

    /// `idle` for every glass pane, `open` for the island while it shows something.
    /// `dark`: the shell stays dark in light style too. `light`: the glass light.
    pub fn set_appearance(&self, idle: f64, open: f64, dark: bool, light: bool, ears: bool) {
        let pct = |o: f64| (o.clamp(0.0, 1.0) * 100.0).round();
        let (idle, open) = (pct(idle), pct(open.max(idle)));
        let mix = |p| format!("color-mix(in srgb, var(--window-bg-color) {p}%, transparent)");
        self.dynamic.load_from_string(&format!(
            ":root, .shell-pane {{ --glass-bg-color: {}; }}
             .island-open {{ --glass-bg-color: {}; }}
             .glass {{ background-color: var(--glass-bg-color); }}
             .in-bar > .ear, .in-bar > .ear .ear-row {{ min-width: 0; min-height: 0; }}
             {}
             {}",
            mix(idle),
            mix(open),
            if light { "" } else { include_str!("flat.css") },
            // This sheet's priority beats the ears' sizes: the ears shrink to nothing.
            if ears { "" } else { ".ear, .ear-row { min-width: 0; min-height: 0; }" }
        ));
        // Like GNOME Shell, the shell stays dark in light style too: this process only
        // has shell widgets. The wallpaper reads the system style itself (Appearance).
        // The gallery sets the scheme from its knobs.
        if !crate::is_fake() {
            let scheme = if dark { adw::ColorScheme::ForceDark } else { adw::ColorScheme::Default };
            adw::StyleManager::default().set_color_scheme(scheme);
        }
    }
}
