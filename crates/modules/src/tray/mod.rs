//! System tray (StatusNotifierItem): items in the top-right wing,
//! one button per app, with its menu.

mod gallery;
mod service;
mod wing;

pub use service::*;

use adw::prelude::*;
use nirikara_core::layer::Side;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "tray", title: "System Tray", icon: "view-more-horizontal-symbolic", description: "The apps' tray icons, in a wing on the right.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let tray = Tray::new();
    if nirikara_core::is_fake() {
        gallery::add(&tray, reg);
    }
    reg.wing_item(Side::TopRight, move |_| {
        let icons = gtk::Box::builder().spacing(2).build();
        wing::build(&tray, &icons);
        // Hidden when no app has a tray icon.
        let p = icons.clone();
        tray.items.subscribe(move |items| p.set_visible(!items.is_empty()));
        icons.upcast()
    });
}
