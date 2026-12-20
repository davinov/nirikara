//! App launcher: an island page. Type to filter, Enter or click to start.

mod page;
mod prefs;
mod providers;

use adw::prelude::*;
use nirikara_core::module::Page;
use nirikara_core::prefs::{Prefs, switch_row};
use nirikara_core::{Module, Registry, Shell, css};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub const MODULE: Module = Module { id: "launcher", title: "App Launcher", icon: "view-app-grid-symbolic", description: "Opens apps from a search page in the island.", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("launcher/style.css"));
    // An optional button at the start of the island, like GNOME's Activities.
    let sh = shell.clone();
    reg.island_item(move |ctx| {
        let icon = gtk::Image::from_icon_name("view-app-grid-symbolic");
        let zone = nirikara_core::island::zone(&icon, ctx.island.clone(), "launcher");
        nirikara_core::widgets::name(&zone, "App Launcher");
        let i = icon.clone();
        sh.config.subscribe(move |c| i.set_visible(c.launcher.island_button));
        zone.upcast()
    });
    // Gallery: the launchers, to type a query in them.
    let launchers: Rc<RefCell<Vec<Weak<page::Launcher>>>> = Rc::default();
    let ls = launchers.clone();
    let finder = crate::dock::Finder::new();
    let niri = shell.niri.clone();
    reg.page("launcher", true, move |ctx| {
        let launcher = page::Launcher::new(ctx, niri.clone(), finder.clone());
        // An island goes away with its output: forget its launcher.
        ls.borrow_mut().retain(|l| l.strong_count() > 0);
        ls.borrow_mut().push(Rc::downgrade(&launcher));
        let l = launcher.clone();
        Page {
            widget: launcher.root.clone().upcast(),
            on_show: Some(Box::new(move || {
                l.reset();
                l.focus();
            })),
            on_hide: None,
        }
    });
    reg.gallery_story("Launcher", |i| i.show("launcher"));
    for (name, query) in [("Launcher: search", "screen"), ("Launcher: calculator", "12*7"), ("Launcher: windows", "docu"), ("Launcher: shell", "bluetooth")] {
        let ls = launchers.clone();
        reg.gallery_story(name, move |i| {
            i.show("launcher");
            ls.borrow().iter().filter_map(Weak::upgrade).for_each(|l| l.set_query(query));
        });
    }
}

fn prefs(p: &mut Prefs) {
    let on = p.config.launcher.island_button;
    let row = switch_row("Button in the Island", on, p.set(|c, on: bool| c.launcher.island_button = on));
    row.set_subtitle("A button at the start of the island opens the launcher");
    p.row("shell", "Behavior", &row);
    prefs::add(p);
}
