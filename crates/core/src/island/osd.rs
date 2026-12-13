//! Volume and brightness feedback: a small glass pane under the island.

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
        // One color at every level: Adwaita styles the default "high" range (over 75 %) differently.
        for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
            bar.remove_offset_value(Some(name));
        }
        let root = gtk::Box::builder().spacing(12).css_classes(["glass", "island-page", "osd-pane"]).build();
        root.append(&icon);
        root.append(&bar);
        Self { root, icon, bar }
    }

    pub fn set(&self, icon: &str, level: f64) {
        self.icon.set_icon_name(Some(icon));
        self.bar.set_value(level.clamp(0.0, 1.0));
    }
}
