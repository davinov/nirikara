//! Power: the power menu page (suspend, hibernate, log out, restart, restart
//! to the firmware setup or another system, power off), and the Lock and Power
//! buttons in quick settings. The menu also lists the apps that block
//! suspend or shutdown.

mod inhibitors;
mod page;
mod session;

use adw::prelude::*;
use gtk::glib;
use nirikara_core::module::Page;
use nirikara_core::prefs::Prefs;
use nirikara_core::{Module, Observable, Registry, Shell, css, widgets};
use session::Targets;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub const MODULE: Module = Module { id: "power", title: "Power Menu", icon: "system-shutdown-symbolic", description: "The power button in quick settings: suspend, restart, log out and power off. It can also restart to the firmware setup or another system.", start, prefs };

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
    // Where the system can restart to. Read again each time the page shows.
    let shown = |text: &'static str| move || Some(text.to_string());
    reg.find("Lock Screen", "lock", "system-lock-screen-symbolic", shown("Lock the session"), |_| lock());
    reg.find("Suspend", "sleep", "weather-clear-night-symbolic", shown("Put the computer to sleep"), |_| session::suspend());
    reg.find("Power Off", "shutdown shut down restart reboot log out logout hibernate", "system-shutdown-symbolic", shown("Power off, restart or log out"), |ctx| {
        ctx.show(PAGE)
    });
    let targets = Observable::new(Targets::default());
    let fake = nirikara_core::is_fake();
    if fake {
        targets.set(session::fake_targets(true, true));
    } else {
        refresh(&targets);
    }
    // Fake blocks for the gallery.
    let blocks: page::Fake = Rc::default();
    let last: Rc<RefCell<Weak<page::Power>>> = Rc::default();
    let (t, b, l) = (targets.clone(), blocks.clone(), last.clone());
    reg.page(PAGE, true, move |ctx| {
        let power = page::Power::new(&ctx.shell, ctx.island.clone(), &t, b.clone());
        l.replace(Rc::downgrade(&power));
        let (p, t) = (power.clone(), t.clone());
        let on_show = move || {
            p.reset();
            if !fake {
                refresh(&t);
            }
        };
        Page { widget: power.root.clone().upcast(), on_show: Some(Box::new(on_show)), on_hide: None }
    });
    let (t, b) = (targets.clone(), blocks.clone());
    reg.gallery_story("Power menu", move |i| {
        t.set(session::fake_targets(true, false));
        b.replace(None);
        i.show(PAGE);
    });
    let (t, b) = (targets.clone(), blocks.clone());
    reg.gallery_story("Power menu: hibernate", move |i| {
        t.set(session::fake_targets(true, true));
        b.replace(None);
        i.show(PAGE);
    });
    let (t, b) = (targets.clone(), blocks.clone());
    reg.gallery_story("Power menu: apps block suspend", move |i| {
        let block = |who: &str, why: &str| inhibitors::Inhibitor { who: who.into(), why: why.into(), pid: 0 };
        t.set(session::fake_targets(true, false));
        b.replace(Some(vec![block("Firefox", "Playing a video"), block("GNOME Software", "Installing updates"), block("backup.sh", "Copying files to the server")]));
        i.show(PAGE);
    });
    for (name, entries) in [("Power menu: restart to", true), ("Power menu: restart to firmware", false)] {
        let (t, b, l) = (targets.clone(), blocks.clone(), last.clone());
        reg.gallery_story(name, move |i| {
            t.set(session::fake_targets(entries, false));
            b.replace(None);
            i.show(PAGE);
            if let Some(p) = l.borrow().upgrade() {
                p.root.set_visible_child_name("restart-to");
            }
        });
    }
}

fn refresh(targets: &Rc<Observable<Targets>>) {
    let t = Rc::downgrade(targets);
    nirikara_core::spawn(async move {
        let new = session::targets().await;
        if let Some(t) = t.upgrade() {
            t.update(new);
        }
    });
}

fn prefs(_: &mut Prefs) {}
