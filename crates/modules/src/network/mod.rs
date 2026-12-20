//! Network: Wi-Fi, wired and VPN, through NetworkManager.
//! Status icon, Wi-Fi, hotspot and VPN tiles, and their sub-pages, the Wi-Fi and VPN password prompt,
//! and a notification to sign in on a captive portal.

mod agent;
mod gallery;
mod hotspot_page;
mod icons;
mod portal;
mod secret_page;
mod service;
mod vpn_auth;
mod vpn_page;
mod wifi_page;

pub use icons::wifi_signal;
pub use service::*;

use gtk::prelude::*;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "network", title: "Network", icon: "network-wireless-symbolic", description: "Wi-Fi, Ethernet and VPN: an icon in the island, tiles in quick settings, and a page to pick a network.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let net = Network::new();
    reg.css(css!("network/style.css"));
    let agent = agent::Agent::new(shell);
    if nirikara_core::is_fake() {
        gallery::add(&net, reg);
        let a = agent.clone();
        reg.gallery_story("Wi-Fi Password", move |_| a.fake_request());
        let a = agent.clone();
        reg.gallery_story("VPN Password", move |_| a.fake_vpn_request());
    } else {
        agent::register(&agent);
    }
    reg.modal_page(agent::PAGE, move |_| secret_page::build(&agent));
    portal::watch(&net);

    let n = net.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::new();
        let i = icon.clone();
        n.state.subscribe(move |s| i.set_icon_name(Some(icons::network(s))));
        icon.upcast()
    });

    // A VPN icon next to the network icon, while a VPN is connected.
    let n = net.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::from_icon_name("network-vpn-symbolic");
        nirikara_core::widgets::name(&icon, "VPN");
        let i = icon.clone();
        n.state.subscribe(move |s| i.set_visible(s.vpns.iter().any(|v| v.active)));
        icon.upcast()
    });

    let n = net.clone();
    reg.quick_tile(move |ctx| {
        let wifi = Tile::new("network-wireless-symbolic", "Wi-Fi", true);
        let net = n.clone();
        wifi.on_toggle(move |on| net.set_wifi_enabled(on));
        let (net, open) = (n.clone(), ctx.quick_page_opener("wifi"));
        wifi.on_arrow(move || {
            net.scan();
            open();
        });
        let w = wifi.clone();
        n.state.subscribe(move |s| {
            w.root.set_visible(s.wifi_device);
            let connected = s.access_points.iter().find(|a| a.active);
            w.set(s.wifi_enabled, connected.map_or("", |a| a.ssid.as_str()));
            w.set_icon(match connected {
                Some(a) => icons::wifi_signal(a.signal),
                None if s.wifi_enabled => "network-wireless-offline-symbolic",
                None => "network-wireless-disabled-symbolic",
            });
        });
        wifi.root.upcast()
    });

    let n = net.clone();
    reg.quick_tile(move |ctx| {
        let tile = Tile::new("network-wireless-hotspot-symbolic", "Hotspot", true);
        let net = n.clone();
        tile.on_toggle(move |on| net.set_hotspot(on));
        tile.on_arrow(ctx.quick_page_opener("hotspot"));
        let (t, net) = (tile.clone(), n.clone());
        let show = Rc::new(move || {
            let s = net.state.get();
            // Hidden when no Wi-Fi card can run a hotspot.
            t.root.set_visible(s.hotspot_device.is_some());
            let subtitle = match (&s.hotspot, net.hotspot_error.get()) {
                (Some(h), _) => h.ssid.clone(),
                (None, Some(_)) => "Could not start".into(),
                (None, None) => String::new(),
            };
            t.set(s.hotspot.is_some(), &subtitle);
        });
        let f = show.clone();
        n.state.subscribe(move |_| f());
        n.hotspot_error.subscribe(move |_| show());
        tile.root.upcast()
    });

    let n = net.clone();
    reg.quick_tile(move |ctx| {
        let vpn = Tile::new("network-vpn-symbolic", "VPN", true);
        let net = n.clone();
        vpn.on_toggle(move |on| {
            // The tile turns the first VPN on, or every active one off.
            let vpns = net.state.get().vpns;
            if on {
                if let Some(v) = vpns.first() {
                    net.set_connection(&v.name, true);
                }
            } else {
                vpns.iter().filter(|v| v.active).for_each(|v| net.set_connection(&v.name, false));
            }
        });
        vpn.on_arrow(ctx.quick_page_opener("vpn"));
        let v = vpn.clone();
        n.state.subscribe(move |s| {
            v.root.set_visible(!s.vpns.is_empty());
            let active = s.vpns.iter().find(|v| v.active);
            v.set(active.is_some(), active.map_or("", |v| v.name.as_str()));
        });
        vpn.root.upcast()
    });

    let (n, n2) = (net.clone(), net.clone());
    reg.find_toggle(
        "Wi-Fi",
        "wifi wlan wireless internet network",
        "network-wireless-symbolic",
        move || {
            let s = n.state.get();
            s.wifi_device.then_some(s.wifi_enabled)
        },
        move |on| n2.set_wifi_enabled(on),
    );
    let (n, n2) = (net.clone(), net.clone());
    reg.find(
        "Wi-Fi Networks",
        "wifi wlan wireless internet network connect",
        "network-wireless-symbolic",
        move || n.state.get().wifi_device.then(|| "Pick a network".to_string()),
        move |ctx| {
            n2.scan();
            ctx.quick_page_opener("wifi")();
        },
    );
    let (n, n2) = (net.clone(), net.clone());
    reg.find_toggle(
        "Hotspot",
        "wifi tethering share internet",
        "network-wireless-hotspot-symbolic",
        move || {
            let s = n.state.get();
            s.hotspot_device.is_some().then_some(s.hotspot.is_some())
        },
        move |on| n2.set_hotspot(on),
    );
    let n = net.clone();
    reg.find(
        "VPN",
        "vpn wireguard openvpn network",
        "network-vpn-symbolic",
        move || (!n.state.get().vpns.is_empty()).then(|| "Connect to a VPN".to_string()),
        |ctx| ctx.quick_page_opener("vpn")(),
    );

    let n = net.clone();
    reg.quick_page("wifi", move |ctx| {
        crate::with_settings_link(wifi_page::page(&n, ctx.quick_page_opener("main")), ctx, "Wi-Fi Settings", "wifi")
    });
    let n = net.clone();
    reg.quick_page("hotspot", move |ctx| {
        crate::with_settings_link(hotspot_page::page(&n, ctx.quick_page_opener("main")), ctx, "Wi-Fi Settings", "wifi")
    });
    reg.quick_page("vpn", move |ctx| {
        crate::with_settings_link(vpn_page::page(&net, ctx.quick_page_opener("main")), ctx, "VPN Settings", "network")
    });
}
