//! Screen brightness, through the backlight in sysfs.
//! Slider in quick settings, and the OSD on each change.

mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_enable, on_spin, section, spin_row};
use nirikara_core::widgets::slider::Slider;
use nirikara_core::{Module, Registry, Shell};
use std::cell::Cell;
use std::rc::Rc;

pub const MODULE: Module = Module { id: "brightness", title: "Brightness", icon: "display-brightness-symbolic", description: "The screen brightness slider in quick settings, and the brightness popup.", start, prefs: |_| {} };

pub const ICON: &str = "display-brightness-symbolic";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let brightness = Brightness::new();
    if nirikara_core::is_fake() {
        gallery(&brightness, reg);
    }

    let started = Cell::new(false);
    let weak = Rc::downgrade(shell);
    brightness.level.subscribe(move |level| {
        let (Some(shell), Some(level)) = (weak.upgrade(), level) else { return };
        if started.replace(true) {
            shell.flash_osd(ICON, *level);
        }
    });

    for (name, delta) in [("brightness-up", 0.05), ("brightness-down", -0.05)] {
        let b = brightness.clone();
        reg.action(name, move || b.step(delta));
    }

    reg.quick_slider(move |_| {
        let slider = Slider::new(ICON, "Brightness");
        slider.icon.set_focusable(false);
        let b = brightness.clone();
        slider.on_change(move |v| b.set(v));
        let s = slider.clone();
        brightness.level.subscribe(move |level| {
            s.root.set_visible(level.is_some());
            s.set(level.unwrap_or(0.0));
        });
        slider.root.upcast()
    });
}

/// Gallery: a backlight section.
fn gallery(brightness: &Rc<Brightness>, reg: &mut Registry) {
    brightness.level.set(Some(0.8));
    let row = section("Backlight");
    let level = spin_row("Brightness", 1.0, 0.05, 0.8);
    row.add_row(&level);
    let (r, l, st) = (row.clone(), level.clone(), brightness.level.clone());
    let apply: Apply = Rc::new(move || st.update(r.enables_expansion().then(|| l.value())));
    on_enable(&row, &apply);
    on_spin(&level, &apply);
    brightness.level.subscribe(move |v| {
        if let Some(v) = v {
            level.set_value(*v);
        }
    });
    reg.gallery_row("hardware", "", &row);
}
