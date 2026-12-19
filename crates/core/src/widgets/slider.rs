//! Icon button plus a 0..1 scale, for volume and brightness.

use gtk::prelude::*;

#[derive(Clone)]
pub struct Slider {
    pub root: gtk::Box,
    pub icon: gtk::Button,
    scale: gtk::Scale,
}

impl Slider {
    /// `name`: what a screen reader calls the scale ("Volume"), and the icon
    /// until the caller names it.
    pub fn new(icon: &str, name: &str) -> Self {
        let icon = gtk::Button::builder().icon_name(icon).css_classes(["flat", "circular"]).build();
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
        super::name(&icon, name);
        super::name(&scale, name);
        scale.set_hexpand(true);
        let root = gtk::Box::builder().spacing(6).build();
        root.append(&icon);
        root.append(&scale);
        Self { root, icon, scale }
    }

    /// An arrow at the end, like the tiles' arrows: opens a page.
    pub fn add_arrow(&self, tooltip: &str, f: impl Fn() + 'static) {
        let arrow = gtk::Button::builder()
            .icon_name("go-next-symbolic")
            .tooltip_text(tooltip)
            .css_classes(["flat", "circular"])
            .build();
        super::name(&arrow, tooltip);
        arrow.connect_clicked(move |_| f());
        self.root.append(&arrow);
    }

    /// Shows a value from the system. Does not call `on_change`.
    pub fn set(&self, value: f64) {
        self.scale.set_value(value);
    }

    /// Only user moves: `change-value` is not emitted by `set_value`.
    pub fn on_change(&self, f: impl Fn(f64) + 'static) {
        self.scale.connect_change_value(move |_, _, v| {
            f(v.clamp(0.0, 1.0));
            gtk::glib::Propagation::Proceed
        });
    }
}
