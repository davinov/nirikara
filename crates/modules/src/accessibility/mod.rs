//! Accessibility: a quick settings tile and page with GNOME's three switches,
//! the screen reader (Orca), large text and high contrast. The tile shows
//! while one of them is on, or always with the module's option.

mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::prefs::{Prefs, switch_row};
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "accessibility", title: "Accessibility", icon: "preferences-desktop-accessibility-symbolic", description: "An Accessibility tile in quick settings, for the screen reader, large text and high contrast.", start, prefs };

const PAGE: &str = "accessibility";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let a11y = Accessibility::new();
    if nirikara_core::is_fake() {
        let a = a11y.clone();
        reg.gallery_story("Accessibility tile hidden", move |i| {
            a.all_off();
            i.open_quick("main");
        });
        let a = a11y.clone();
        reg.gallery_story("Accessibility tile", move |i| {
            a.all_off();
            a.set(Opt::LargeText, true);
            i.open_quick("main");
        });
        let a = a11y.clone();
        reg.gallery_story("Accessibility", move |i| {
            a.all_off();
            a.set(Opt::ScreenReader, true);
            i.open_quick(PAGE);
        });
    }

    let (a, sh) = (a11y.clone(), shell.clone());
    reg.quick_tile(move |ctx| {
        let tile = Tile::new("preferences-desktop-accessibility-symbolic", "Accessibility", true);
        let open = Rc::new(ctx.quick_page_opener(PAGE));
        let (a2, o) = (a.clone(), open.clone());
        // On: the tile turns everything off. Off: it opens the page.
        tile.on_toggle(move |on| if on { o() } else { a2.all_off() });
        tile.on_arrow(move || open());
        let t = tile.clone();
        a.any.subscribe(move |on| t.set(*on, ""));
        let (root, any, config) = (tile.root.clone(), a.any.clone(), sh.config.clone());
        let show = Rc::new(move || root.set_visible(any.get() || config.get().accessibility.always_show));
        let s = show.clone();
        a.any.subscribe(move |_| s());
        sh.config.subscribe(move |_| show());
        tile.root.upcast()
    });

    reg.find_quick_page("Accessibility", "a11y screen reader large text high contrast", "preferences-desktop-accessibility-symbolic", PAGE);
    reg.quick_page(PAGE, move |ctx| page::page(&a11y, ctx.quick_page_opener("main")).upcast());
}

fn prefs(p: &mut Prefs) {
    let on = p.config.accessibility.always_show;
    let row = switch_row("Always Show the Tile", on, p.set(|c, on: bool| c.accessibility.always_show = on));
    row.set_subtitle("Without it, the tile shows only while an option is on");
    p.row("shell", "Behavior", &row);
}
