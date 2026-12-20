//! Icon button plus a 0..1 scale, for volume and brightness.

use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Slider {
    pub root: gtk::Box,
    pub icon: gtk::Button,
    scale: gtk::Scale,
    /// 0 for a smooth scale, else the number of steps after 0.
    steps: Rc<Cell<u32>>,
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
        Self { root, icon, scale, steps: Rc::default() }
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

    /// Makes user moves snap to `steps` steps after 0. 0 keeps it smooth.
    pub fn set_steps(&self, steps: u32) {
        self.steps.set(steps);
        // Arrow keys and Page Up/Down must move by a whole step, else they
        // snap back to the same level.
        let adj = self.scale.adjustment();
        if steps == 0 {
            adj.set_step_increment(0.01);
            adj.set_page_increment(0.1);
        } else {
            let step = 1.0 / f64::from(steps);
            adj.set_step_increment(step);
            adj.set_page_increment(step);
        }
    }

    /// Only user moves: `change-value` is not emitted by `set_value`.
    pub fn on_change(&self, f: impl Fn(f64) + 'static) {
        let steps = self.steps.clone();
        self.scale.connect_change_value(move |scale, _, v| {
            let v = snap(v, steps.get());
            // Set the value here: else GTK keeps the raw value, not the step.
            scale.set_value(v);
            f(v);
            gtk::glib::Propagation::Stop
        });
    }
}

fn snap(value: f64, steps: u32) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if steps == 0 {
        return value;
    }
    let n = f64::from(steps);
    (value * n).round() / n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_steps() {
        assert_eq!(snap(0.4, 2), 0.5);
        assert_eq!(snap(0.2, 2), 0.0);
        assert_eq!(snap(1.3, 3), 1.0);
        assert_eq!(snap(0.42, 0), 0.42);
    }
}
