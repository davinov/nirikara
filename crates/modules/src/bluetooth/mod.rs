//! Bluetooth, through BlueZ: status icon, tile and the devices page.

mod agent;
mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "bluetooth", title: "Bluetooth", icon: "bluetooth-active-symbolic", description: "A Bluetooth tile in quick settings, with a page to connect, pair and forget devices.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let bt = Bluetooth::new();
    if nirikara_core::is_fake() {
        gallery(&bt, reg);
    }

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

    reg.quick_page("bluetooth", move |ctx| {
        // No GNOME Settings link: its Bluetooth panel needs gsd-rfkill, which only gnome-session starts.
        page::page(&bt, ctx.quick_page_opener("main")).upcast()
    });
}

fn sample() -> BluetoothState {
    let dev = |path: &str, name: &str, icon: &str, connected, paired| Device {
        path: path.into(),
        name: name.into(),
        icon: icon.into(),
        connected,
        paired,
    };
    BluetoothState {
        available: true,
        powered: true,
        discovering: false,
        discoverable: false,
        name: "Framework Laptop".into(),
        devices: vec![
            dev("/hci0/dev_1", "Headphones", "audio-headphones", true, true),
            dev("/hci0/dev_2", "Keyboard", "input-keyboard", false, true),
            // Found by discovery. The phone asks to confirm a code, the mouse does not.
            dev("/hci0/dev_3", "Pixel Phone", "phone", false, false),
            dev("/hci0/dev_4", "Travel Mouse", "input-mouse", false, false),
            dev("/hci0/dev_5", "Car Kit", "audio-card", false, false),
        ],
    }
}

/// Gallery: pairing without BlueZ. A phone asks to confirm a code first.
fn fake_pair(bt: &Rc<Bluetooth>, path: &str) {
    if bt.state.get().devices.iter().any(|d| d.path == path && d.icon == "phone") {
        return bt.show_prompt(Prompt::Confirm("482913".into()));
    }
    let (b, path) = (bt.clone(), path.to_string());
    gtk::glib::timeout_add_seconds_local_once(1, move || fake_paired(&b, &path));
}

fn fake_paired(bt: &Bluetooth, path: &str) {
    let mut s = bt.state.get();
    s.devices.iter_mut().filter(|d| d.path == path).for_each(|d| (d.paired, d.connected) = (true, true));
    bt.state.update(s);
    bt.pairing.set(None);
}

/// Gallery: a Bluetooth section.
fn gallery(bt: &Rc<Bluetooth>, reg: &mut Registry) {
    bt.state.set(sample());
    // The page with a pairing prompt.
    let story = |reg: &mut Registry, name, path: &'static str, prompt: fn() -> Prompt| {
        let b = bt.clone();
        reg.gallery_story(name, move |i| {
            i.open_quick("bluetooth");
            b.pairing.set(Some(Pairing { path: path.into(), prompt: Some(prompt()), failed: false, incoming: false }));
        });
    };
    story(reg, "Bluetooth: confirm code", "/hci0/dev_3", || Prompt::Confirm("482913".into()));
    story(reg, "Bluetooth: type code", "/hci0/dev_4", || Prompt::Type("719305".into()));
    story(reg, "Bluetooth: PIN code", "/hci0/dev_5", || Prompt::Pin("Car Kit".into()));
    story(reg, "Bluetooth: passkey", "/hci0/dev_3", || Prompt::Passkey("Pixel Phone".into()));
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
            if let Some(o) = now.devices.iter().find(|o| o.path == d.path) {
                (d.connected, d.paired) = (o.connected, o.paired);
            }
        }
        b.discovering = now.discovering && b.powered;
        b.discoverable = now.discoverable && b.powered;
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
