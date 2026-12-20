//! Gallery: a backlight section.

use super::Brightness;
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{bind, on_spin, section, spin_row};
use std::rc::Rc;

pub fn add(brightness: &Rc<Brightness>, reg: &mut Registry) {
    brightness.level.set(Some(0.8));
    let row = section("Backlight");
    let level = spin_row("Brightness", 1.0, 0.05, 0.8);
    row.add_row(&level);
    let (l, w) = (level.clone(), level.clone());
    let apply = bind(&row, &brightness.level, move || l.value(), move |v| w.set_value(*v));
    on_spin(&level, &apply);
    reg.gallery_row("hardware", "", &row);
}
