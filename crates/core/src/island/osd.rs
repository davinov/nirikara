//! Volume and brightness feedback.

use gtk::prelude::*;

pub struct Osd {
    pub root: gtk::Box,
    icon: gtk::Image,
    bar: gtk::LevelBar,
}

impl Osd {
    pub fn new() -> Self {
        let icon = gtk::Image::new();
        let bar = gtk::LevelBar::builder().width_request(160).valign(gtk::Align::Center).build();
        let root = gtk::Box::builder().spacing(12).css_classes(["island-page"]).build();
        root.append(&icon);
        root.append(&bar);
        Self { root, icon, bar }
    }

    pub fn set(&self, icon: &str, level: f64) {
        self.icon.set_icon_name(Some(icon));
        self.bar.set_value(level.clamp(0.0, 1.0));
    }
}
