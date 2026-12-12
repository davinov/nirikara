//! System tray (StatusNotifierItem): a pill in the top-right corner,
//! one button per app, with its menu.

mod fake;
mod service;
mod wing;

pub use service::*;

use adw::prelude::*;
use niri_shell_core::layer::Side;
use niri_shell_core::prefs::{Prefs, switch_row};
use niri_shell_core::{Module, Registry, Shell, wings};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "tray", title: "System Tray", start, prefs };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let tray = Tray::new();
    if niri_shell_core::is_fake() {
        fake::gallery(&tray, reg);
    }
    reg.wing(Side::TopRight, move |ctx| {
        let pill = wings::pill();
        wing::build(&tray, &pill);
        // Hidden when disabled in the config or when no app has a tray icon.
        let (p, config) = (pill.clone(), ctx.shell.config.clone());
        tray.items.subscribe(move |items| p.set_visible(config.get().wings.tray && !items.is_empty()));
        let (p, items) = (pill.clone(), tray.items.clone());
        ctx.shell.config.subscribe(move |c| p.set_visible(c.wings.tray && !items.get().is_empty()));
        pill.upcast()
    });
}

fn prefs(p: &mut Prefs) {
    let row = switch_row("System Tray", p.config.wings.tray, p.set(|c, on: bool| c.wings.tray = on));
    p.row("shell", "Wings", &row);
}
