//! CSS: a static sheet plus a small generated one for the opacity setting.

use gtk::gdk;

pub struct Style {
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
        Self { dynamic }
    }

    pub fn set_opacity(&self, opacity: f64) {
        let pct = (opacity.clamp(0.0, 1.0) * 100.0).round();
        self.dynamic.load_from_string(&format!(
            ".pill {{ background-color: color-mix(in srgb, var(--window-bg-color) {pct}%, transparent); }}"
        ));
    }
}
