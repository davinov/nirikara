//! Gallery: sample networks, and a Wi-Fi section plus an "Ethernet Cable" row.

use super::{AccessPoint, Network, NetworkState, Primary, Vpn};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use std::rc::Rc;

fn sample() -> NetworkState {
    let ap =
        |ssid: &str, signal, active| AccessPoint { ssid: ssid.into(), signal, secure: true, active, known: active };
    NetworkState {
        wifi_device: true,
        wifi_enabled: true,
        primary: Primary::Wifi { ssid: "Home".into(), signal: 82 },
        access_points: vec![ap("Home", 82, true), ap("Café", 55, false), ap("Neighbour 5G", 30, false)],
        vpns: vec![Vpn { name: "Work".into(), active: false }],
        portal: false,
        hotspot_device: Some("wlan0".into()),
        hotspot: None,
    }
}

pub fn add(net: &Rc<Network>, reg: &mut Registry) {
    net.state.set(sample());
    let state = net.state.clone();
    let row = section("Wi-Fi");
    let enabled = switch_row("Enabled", true);
    let connected = switch_row("Connected to “Home”", true);
    let signal = spin_row("Signal %", 100.0, 5.0, 82.0);
    row.add_row(&enabled);
    row.add_row(&connected);
    row.add_row(&signal);
    let portal = switch_row("Needs a Sign-In", false);
    row.add_row(&portal);
    let cable = switch_row("Ethernet Cable", false);

    let (r, e, c, s, p, w, st) =
        (row.clone(), enabled.clone(), connected.clone(), signal.clone(), portal.clone(), cable.clone(), state.clone());
    let apply: Apply = Rc::new(move || {
        let mut n = sample();
        // The VPN and hotspot tiles may have changed them.
        let old = st.get();
        n.vpns = old.vpns;
        n.hotspot = old.hotspot;
        n.wifi_device = r.enables_expansion();
        n.wifi_enabled = n.wifi_device && e.is_active();
        n.hotspot_device = n.wifi_device.then(|| "wlan0".into());
        n.hotspot = n.hotspot.filter(|_| n.wifi_device);
        let signal = s.value() as u8;
        let home_active = n.wifi_enabled && c.is_active();
        if n.wifi_enabled {
            n.access_points[0].active = home_active;
            n.access_points[0].signal = signal;
        } else {
            n.access_points.clear();
        }
        // Like NetworkManager: the cable wins over Wi-Fi.
        n.primary = if w.is_active() {
            Primary::Wired
        } else if home_active {
            Primary::Wifi { ssid: "Home".into(), signal }
        } else {
            Primary::None
        };
        n.portal = n.primary != Primary::None && p.is_active();
        st.update(n);
    });
    on_enable(&row, &apply);
    for sw in [&enabled, &connected, &portal, &cable] {
        on_switch(sw, &apply);
    }
    on_spin(&signal, &apply);
    // The Wi-Fi tile in quick settings turns the radio on and off.
    state.subscribe(move |n| {
        if n.wifi_device {
            enabled.set_active(n.wifi_enabled);
        }
    });
    let p = portal.clone();
    reg.gallery_story("Island: Wi-Fi sign-in", move |_| {
        p.set_active(false);
        p.set_active(true);
    });
    reg.gallery_row("hardware", "", &row);
    reg.gallery_row("hardware", "", &cable);
    let n = net.clone();
    reg.gallery_story("Island: VPN connected", move |_| n.set_connection("Work", true));
    let n = net.clone();
    reg.gallery_story("Hotspot: off", move |i| {
        n.set_hotspot(false);
        i.open_quick("hotspot");
    });
    let n = net.clone();
    reg.gallery_story("Hotspot: on", move |i| {
        n.set_hotspot(true);
        i.open_quick("hotspot");
    });
    let n = net.clone();
    reg.gallery_story("Hotspot: failed", move |i| {
        n.set_hotspot(false);
        n.hotspot_error.set(Some("Install dnsmasq to share this connection.".into()));
        i.open_quick("hotspot");
    });
}
