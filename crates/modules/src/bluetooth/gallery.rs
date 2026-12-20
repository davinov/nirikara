//! Gallery: sample devices, pairing without BlueZ, and a Bluetooth section.

use super::{Bluetooth, BluetoothState, Device, Pairing, Prompt};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use std::rc::Rc;

fn sample() -> BluetoothState {
    let dev = |path: &str, name: &str, icon: &str, connected, paired, battery| Device {
        path: path.into(),
        name: name.into(),
        icon: icon.into(),
        connected,
        paired,
        battery,
    };
    BluetoothState {
        available: true,
        powered: true,
        discovering: false,
        discoverable: false,
        name: "Framework Laptop".into(),
        devices: vec![
            dev("/hci0/dev_1", "Headphones", "audio-headphones", true, true, Some(80)),
            dev("/hci0/dev_6", "MX Mouse", "input-mouse", true, true, Some(55)),
            // A speaker on mains power gives no level.
            dev("/hci0/dev_7", "Speaker", "audio-speakers", true, true, None),
            dev("/hci0/dev_2", "Keyboard", "input-keyboard", false, true, None),
            // Found by discovery. The phone asks to confirm a code, the mouse does not.
            dev("/hci0/dev_3", "Pixel Phone", "phone", false, false, None),
            dev("/hci0/dev_4", "Travel Mouse", "input-mouse", false, false, None),
            dev("/hci0/dev_5", "Car Kit", "audio-card", false, false, None),
        ],
    }
}

/// Gallery: pairing without BlueZ. A phone asks to confirm a code first.
pub(super) fn fake_pair(bt: &Rc<Bluetooth>, path: &str) {
    if bt.state.get().devices.iter().any(|d| d.path == path && d.icon == "phone") {
        return bt.show_prompt(Prompt::Confirm("482913".into()));
    }
    let (b, path) = (bt.clone(), path.to_string());
    gtk::glib::timeout_add_seconds_local_once(1, move || fake_paired(&b, &path));
}

pub(super) fn fake_paired(bt: &Bluetooth, path: &str) {
    let mut s = bt.state.get();
    s.devices.iter_mut().filter(|d| d.path == path).for_each(|d| (d.paired, d.connected) = (true, true));
    bt.state.update(s);
    bt.pairing.set(None);
}

/// Gallery: a Bluetooth section.
pub fn add(bt: &Rc<Bluetooth>, reg: &mut Registry) {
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
    // The keyboard connects with a low battery: the page, and one notification.
    let b = bt.clone();
    reg.gallery_story("Bluetooth: low battery", move |i| {
        i.open_quick("bluetooth");
        let mut s = b.state.get();
        s.devices.iter_mut().filter(|d| d.path == "/hci0/dev_2").for_each(|d| {
            d.connected = true;
            d.battery = Some(12);
        });
        b.state.update(s);
    });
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
