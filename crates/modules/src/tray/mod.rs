//! System tray (StatusNotifierItem): a glass pane in the top-right corner,
//! one button per app, with its menu.

mod gallery;
mod service;
mod wing;

pub use service::*;

use adw::prelude::*;
use niri_shell_core::layer::Side;
use niri_shell_core::{Module, Registry, Shell, wings};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "tray", title: "System Tray", icon: "view-more-horizontal-symbolic", description: "The apps' tray icons, in a wing on the right.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let tray = Tray::new();
    if niri_shell_core::is_fake() {
        gallery::add(&tray, reg);
    }
    reg.wing(Side::TopRight, move |_| {
        let glass = wings::glass();
        wing::build(&tray, &glass);
        // Hidden when no app has a tray icon.
        let p = glass.clone();
        tray.items.subscribe(move |items| p.set_visible(!items.is_empty()));
        glass.upcast()
    });
}
