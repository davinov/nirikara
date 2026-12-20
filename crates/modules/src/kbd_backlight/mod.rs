//! Keyboard backlight: a slider in quick settings, under screen brightness,
//! and the OSD on each change.

mod gallery;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::widgets::slider::Slider;
use nirikara_core::{Module, Registry, Shell};
use std::cell::Cell;
use std::rc::Rc;

pub const ICON: &str = "keyboard-brightness-symbolic";

pub const MODULE: Module = Module { id: "kbd_backlight", title: "Keyboard Backlight", icon: ICON, description: "The keyboard backlight slider in quick settings, and its popup.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let backlight = KbdBacklight::new();
    if nirikara_core::is_fake() {
        gallery::add(&backlight, reg);
    }

    // UPower tells each change, also from the keys: the OSD follows it.
    let started = Cell::new(false);
    let weak = Rc::downgrade(shell);
    backlight.level.subscribe(move |level| {
        let (Some(shell), Some(level)) = (weak.upgrade(), level) else { return };
        if started.replace(true) {
            shell.flash_osd(ICON, *level);
        }
    });

    reg.quick_slider(move |_| {
        let slider = Slider::new(ICON, "Keyboard Backlight");
        slider.icon.set_focusable(false);
        let b = backlight.clone();
        slider.on_change(move |v| b.set(v));
        let s = slider.clone();
        let b = backlight.clone();
        backlight.level.subscribe(move |level| {
            // UPower gives the steps with the first level.
            s.set_steps(b.steps());
            s.root.set_visible(level.is_some());
            s.set(level.unwrap_or(0.0));
        });
        slider.root.upcast()
    });
}
