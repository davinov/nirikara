//! Bluetooth, through BlueZ: status icon, tile and the devices page.

mod agent;
mod gallery;
mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "bluetooth", title: "Bluetooth", icon: "bluetooth-active-symbolic", description: "A Bluetooth tile in quick settings, with a page to connect, pair and forget devices.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let bt = Bluetooth::new();
    if nirikara_core::is_fake() {
        gallery::add(&bt, reg);
    }

    // One notification when a connected device gets low, through the notifications module.
    let notified = std::cell::RefCell::new(Vec::new());
    bt.state.subscribe(move |s| {
        for d in newly_low(s, &mut notified.borrow_mut()) {
            let Some(notes) = crate::notifications::current() else { continue };
            let body = format!("{} % left", d.battery.unwrap_or_default());
            notes.post(false, "Bluetooth", &d.icon, &format!("{} Battery Low", d.name), &body, &[], |_| {});
        }
    });

    let b = bt.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::from_icon_name("bluetooth-active-symbolic");
        nirikara_core::widgets::name(&icon, "Bluetooth Connected");
        let i = icon.clone();
        b.state.subscribe(move |s| i.set_visible(s.devices.iter().any(|d| d.connected)));
        icon.upcast()
    });

    let b = bt.clone();
    reg.quick_tile(move |ctx| {
        let tile = Tile::new("bluetooth-symbolic", "Bluetooth", true);
        let bt = b.clone();
        tile.on_toggle(move |on| bt.set_powered(on));
        tile.on_arrow(ctx.quick_page_opener("bluetooth"));
        let t = tile.clone();
        b.state.subscribe(move |s| {
            t.root.set_visible(s.available);
            let connected: Vec<_> = s.devices.iter().filter(|d| d.connected).collect();
            let sub = match connected.len() {
                0 => String::new(),
                1 => connected[0].name.clone(),
                n => format!("{n} devices"),
            };
            t.set(s.powered, &sub);
        });
        tile.root.upcast()
    });

    let b = bt.clone();
    reg.find_toggle(
        "Bluetooth",
        "",
        "bluetooth-symbolic",
        move || b.state.get().available.then(|| b.state.get().powered),
        {
            let bt = bt.clone();
            move |on| bt.set_powered(on)
        },
    );
    let b = bt.clone();
    let shown = move || b.state.get().available.then(|| "Connect, pair and forget devices".to_string());
    reg.find("Bluetooth Devices", "headphones pair connect", "bluetooth-symbolic", shown, |ctx| ctx.quick_page_opener("bluetooth")());

    reg.quick_page("bluetooth", move |ctx| {
        // No GNOME Settings link: its Bluetooth panel needs gsd-rfkill, which only gnome-session starts.
        page::page(&bt, ctx.quick_page_opener("main")).upcast()
    });
}
