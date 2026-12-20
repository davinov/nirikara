//! Power: the power menu page (suspend, log out, restart, power off),
//! and the Lock and Power buttons in quick settings. The menu also lists
//! the apps that block suspend or shutdown.

mod inhibitors;
mod page;
mod session;

use adw::prelude::*;
use gtk::glib;
use nirikara_core::module::Page;
use nirikara_core::prefs::Prefs;
use nirikara_core::{Module, Registry, Shell, css, widgets};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "power", title: "Power Menu", icon: "system-shutdown-symbolic", description: "The power button in quick settings: suspend, restart, log out and power off.", start, prefs };

/// The island page, also the D-Bus action for keybinds.
const PAGE: &str = "power-menu";

pub fn lock() {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: lock skipped");
    }
    // logind asks the Screen Lock module, or any other locker that listens to it.
    let mut cmd = "loginctl lock-session".to_string();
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
            lock();
        })
        .upcast()
    });
    reg.quick_button(|ctx| {
        let ctx = ctx.clone();
        widgets::round_button("system-shutdown-symbolic", "Power", move || ctx.show(PAGE)).upcast()
    });
    let fake: page::Fake = Rc::default();
    let f = fake.clone();
    reg.page(PAGE, true, move |ctx| {
        let power = page::Power::new(&ctx.shell, ctx.island.clone(), f.clone());
        let p = power.clone();
        Page { widget: power.root.clone().upcast(), on_show: Some(Box::new(move || p.reset())), on_hide: None }
    });
    let f = fake.clone();
    reg.gallery_story("Power menu", move |i| {
        f.replace(None);
        i.show(PAGE);
    });
    reg.gallery_story("Power menu: apps block suspend", move |i| {
        let block = |who: &str, why: &str| inhibitors::Inhibitor { who: who.into(), why: why.into(), pid: 0 };
        fake.replace(Some(vec![block("Firefox", "Playing a video"), block("GNOME Software", "Installing updates"), block("backup.sh", "Copying files to the server")]));
        i.show(PAGE);
    });
}

fn prefs(_: &mut Prefs) {}
