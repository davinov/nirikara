//! Power: the power menu page (lock, suspend, log out, restart, power off),
//! and the Lock and Power buttons in quick settings.

mod page;
mod session;

use adw::prelude::*;
use gtk::glib;
use niri_shell_core::module::Page;
use niri_shell_core::prefs::{Prefs, entry_row};
use niri_shell_core::{Module, Registry, Shell, css, widgets};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "power", title: "Power Menu", start, prefs };

/// The island page, also the D-Bus action for keybinds.
const PAGE: &str = "power-menu";

pub fn lock(shell: &Shell) {
    if niri_shell_core::is_fake() {
        return eprintln!("fake mode: lock skipped");
    }
    let mut cmd = shell.config.get().commands.lock;
    if crate::lock::nested() {
        // loginctl would lock the real session: lock the nested one, in demo mode.
        cmd = format!("{} --demo", crate::lock::exe().display());
    }
    if let Err(e) = glib::spawn_command_line_async(&cmd) {
        eprintln!("lock: {e}");
    }
}

pub fn log_out(shell: &Shell) {
    shell.niri.action(niri_ipc::Action::Quit { skip_confirmation: true });
}

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("power/style.css"));
    reg.quick_button(|ctx| {
        let ctx = ctx.clone();
        widgets::round_button("system-lock-screen-symbolic", "Lock", move || {
            ctx.collapse();
            lock(&ctx.shell);
        })
        .upcast()
    });
    reg.quick_button(|ctx| {
        let ctx = ctx.clone();
        widgets::round_button("system-shutdown-symbolic", "Power", move || ctx.show(PAGE)).upcast()
    });
    reg.page(PAGE, true, |ctx| {
        let power = page::Power::new(&ctx.shell, ctx.island.clone());
        let p = power.clone();
        Page { widget: power.root.clone().upcast(), on_show: Some(Box::new(move || p.reset())) }
    });
    reg.gallery_story("Power menu", |i| i.show(PAGE));
}

fn prefs(p: &mut Prefs) {
    let lock = entry_row("Lock Command", &p.config.commands.lock, p.set(|c, t: String| c.commands.lock = t));
    p.row("shell", "Commands", &lock);
}
