//! Gallery: a keyboard backlight section, and a quick settings story.

use super::KbdBacklight;
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::island::QUICK_SETTINGS;
use nirikara_core::knobs::{bind, on_spin, section, spin_row};
use std::rc::Rc;

pub fn add(backlight: &Rc<KbdBacklight>, reg: &mut Registry) {
    backlight.level.set(Some(0.5));
    let b = backlight.clone();
    reg.gallery_story("Quick settings: keyboard backlight", move |i| {
        b.level.update(Some(0.5));
        i.show(QUICK_SETTINGS);
    });

    let row = section("Keyboard backlight");
    let level = spin_row("Brightness", 1.0, 0.5, 0.5);
    row.add_row(&level);
    let (l, w) = (level.clone(), level.clone());
    let apply = bind(&row, &backlight.level, move || l.value(), move |v| w.set_value(*v));
    on_spin(&level, &apply);
    reg.gallery_row("hardware", "", &row);
}
