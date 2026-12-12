//! Bluetooth, through BlueZ: status icon, tile and the devices page.

mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use niri_shell_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use niri_shell_core::widgets::tile::Tile;
use niri_shell_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "bluetooth", title: "Bluetooth", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let bt = Bluetooth::new();
    if niri_shell_core::is_fake() {
        gallery(&bt, reg);
    }

    let b = bt.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::from_icon_name("bluetooth-active-symbolic");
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

    reg.quick_page("bluetooth", move |ctx| page::page(&bt, ctx.quick_page_opener("main")).upcast());
}

fn sample() -> BluetoothState {
    let dev = |path: &str, name: &str, icon: &str, connected| Device {
        path: path.into(),
        name: name.into(),
        icon: icon.into(),
        connected,
    };
    BluetoothState {
        available: true,
        powered: true,
        devices: vec![
            dev("/hci0/dev_1", "Headphones", "audio-headphones", true),
            dev("/hci0/dev_2", "Keyboard", "input-keyboard", false),
        ],
    }
}

/// Gallery: a Bluetooth section.
fn gallery(bt: &Rc<Bluetooth>, reg: &mut Registry) {
    bt.state.set(sample());
    let row = section("Bluetooth");
    let powered = switch_row("Powered", true);
    let headphones = switch_row("Headphones Connected", true);
    row.add_row(&powered);
    row.add_row(&headphones);
    let (r, p, h, st) = (row.clone(), powered.clone(), headphones.clone(), bt.state.clone());
    let apply: Apply = Rc::new(move || {
        if !r.enables_expansion() {
            return st.update(Default::default());
        }
        let mut b = sample();
        b.powered = p.is_active();
        // Keep what the Bluetooth page changed for the other devices.
        let now = st.get();
        for d in &mut b.devices {
            d.connected = now.devices.iter().find(|o| o.path == d.path).is_some_and(|o| o.connected);
        }
        b.devices[0].connected = h.is_active();
        st.update(b);
    });
    on_enable(&row, &apply);
    on_switch(&powered, &apply);
    on_switch(&headphones, &apply);
    bt.state.subscribe(move |b| {
        if b.available {
            powered.set_active(b.powered);
            headphones.set_active(b.devices.first().is_some_and(|d| d.connected));
        }
    });
    reg.gallery_row("hardware", "", &row);
}
