//! Quick settings: sliders and toggle tiles, with sub-pages for
//! Wi-Fi, Bluetooth and VPN.

use super::{bluetooth, vpn, wifi};
use crate::icons;
use crate::island::{Island, Page};
use crate::shell::Shell;
use crate::widgets::{slider::Slider, tile::Tile};
use gtk::prelude::*;
use niri_shell_services::power_profiles::PROFILES;
use std::rc::{Rc, Weak};

pub struct QuickSettings {
    pub root: gtk::Stack,
}

fn round_button(icon: &str, tooltip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["round"]).build();
    b.connect_clicked(move |_| f());
    b
}

impl QuickSettings {
    pub fn new(shell: &Rc<Shell>, island: Weak<Island>) -> Rc<Self> {
        let root = gtk::Stack::builder()
            .css_classes(["island-page", "panel"])
            .width_request(380)
            .vhomogeneous(false)
            .interpolate_size(true)
            .transition_type(gtk::StackTransitionType::SlideLeftRight)
            .build();
        let back = {
            let root = root.clone();
            move || root.set_visible_child_name("main")
        };
        root.add_named(&main_page(shell, &root, island), Some("main"));
        root.add_named(&wifi::page(shell, back.clone()), Some("wifi"));
        root.add_named(&bluetooth::page(shell, back.clone()), Some("bluetooth"));
        root.add_named(&vpn::page(shell, back), Some("vpn"));
        Rc::new(Self { root })
    }

    pub fn reset(&self) {
        self.root.set_visible_child_name("main");
    }
}

fn main_page(shell: &Rc<Shell>, stack: &gtk::Stack, island: Weak<Island>) -> gtk::Box {
    let svc = &shell.services;
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();

    // Header: battery on the left, actions on the right.
    let battery = gtk::Label::builder().hexpand(true).xalign(0.0).css_classes(["heading"]).build();
    let battery_icon = gtk::Image::new();
    let header = gtk::Box::builder().spacing(8).build();
    header.append(&battery_icon);
    header.append(&battery);
    svc.battery.state.subscribe({
        let (label, icon) = (battery.clone(), battery_icon.clone());
        move |b| {
            label.set_label(&if b.present { format!("{:.0} %", b.percent) } else { String::new() });
            icon.set_icon_name(Some(&b.icon));
            icon.set_visible(b.present);
        }
    });
    let s = shell.clone();
    let i = island.clone();
    header.append(&round_button("emblem-system-symbolic", "Settings", move || {
        s.open_settings();
        if let Some(i) = i.upgrade() {
            i.collapse();
        }
    }));
    let s = shell.clone();
    let i = island.clone();
    header.append(&round_button("system-lock-screen-symbolic", "Lock", move || {
        if let Some(i) = i.upgrade() {
            i.collapse();
        }
        s.lock();
    }));
    header.append(&round_button("system-shutdown-symbolic", "Power", move || {
        if let Some(i) = island.upgrade() {
            i.show(Page::Power);
        }
    }));
    page.append(&header);

    // Sliders
    let volume = Slider::new("audio-volume-high-symbolic");
    let audio = svc.audio.clone();
    volume.on_change(move |v| audio.set_volume(v));
    let audio = svc.audio.clone();
    volume.icon.connect_clicked(move |_| audio.toggle_mute());
    svc.audio.state.subscribe({
        let volume = volume.clone();
        move |a| {
            volume.root.set_visible(a.is_some());
            volume.icon.set_icon_name(icons::volume(*a));
            if let Some(a) = a {
                volume.set(a.volume);
            }
        }
    });
    page.append(&volume.root);

    let brightness = Slider::new(icons::BRIGHTNESS);
    let b = svc.brightness.clone();
    brightness.on_change(move |v| b.set(v));
    svc.brightness.level.subscribe({
        let brightness = brightness.clone();
        move |level| {
            brightness.root.set_visible(level.is_some());
            brightness.set(level.unwrap_or(0.0));
        }
    });
    page.append(&brightness.root);

    // Tiles, two per row
    let grid = gtk::Grid::builder().column_spacing(10).row_spacing(10).column_homogeneous(true).build();
    let open = |name: &'static str| {
        let stack = stack.clone();
        move || stack.set_visible_child_name(name)
    };

    let wifi = Tile::new("network-wireless-symbolic", "Wi-Fi", true);
    let net = svc.network.clone();
    wifi.on_toggle(move |on| net.set_wifi_enabled(on));
    let net = svc.network.clone();
    let open_wifi = open("wifi");
    wifi.on_arrow(move || {
        net.scan();
        open_wifi();
    });
    svc.network.state.subscribe({
        let wifi = wifi.clone();
        move |s| {
            wifi.root.set_visible(s.wifi_device);
            let connected = s.access_points.iter().find(|a| a.active);
            wifi.set(s.wifi_enabled, connected.map_or("", |a| a.ssid.as_str()));
            wifi.set_icon(match connected {
                Some(a) => icons::wifi_signal(a.signal),
                None if s.wifi_enabled => "network-wireless-offline-symbolic",
                None => "network-wireless-disabled-symbolic",
            });
        }
    });

    let bt = Tile::new("bluetooth-symbolic", "Bluetooth", true);
    let b = svc.bluetooth.clone();
    bt.on_toggle(move |on| b.set_powered(on));
    bt.on_arrow(open("bluetooth"));
    svc.bluetooth.state.subscribe({
        let bt = bt.clone();
        move |s| {
            bt.root.set_visible(s.available);
            let connected: Vec<_> = s.devices.iter().filter(|d| d.connected).collect();
            let sub = match connected.len() {
                0 => String::new(),
                1 => connected[0].name.clone(),
                n => format!("{n} devices"),
            };
            bt.set(s.powered, &sub);
        }
    });

    let vpn = Tile::new("network-vpn-symbolic", "VPN", true);
    let net = svc.network.clone();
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
    vpn.on_arrow(open("vpn"));
    svc.network.state.subscribe({
        let vpn = vpn.clone();
        move |s| {
            vpn.root.set_visible(!s.vpns.is_empty());
            let active = s.vpns.iter().find(|v| v.active);
            vpn.set(active.is_some(), active.map_or("", |v| v.name.as_str()));
        }
    });

    let dark = Tile::new("weather-clear-night-symbolic", "Dark Style", false);
    let a = svc.appearance.clone();
    dark.on_toggle(move |on| a.set_dark(on));
    svc.appearance.dark.subscribe({
        let dark = dark.clone();
        move |on| dark.set(*on, "")
    });

    let profile = Tile::new("power-profile-balanced-symbolic", "Power Mode", false);
    let pp = svc.power_profiles.clone();
    profile.on_toggle(move |_| {
        // Click cycles through the profiles.
        let current = pp.active.get().unwrap_or_default();
        let i = PROFILES.iter().position(|p| *p == current).unwrap_or(0);
        pp.set(PROFILES[(i + 1) % PROFILES.len()]);
    });
    svc.power_profiles.active.subscribe({
        let profile = profile.clone();
        move |p| {
            profile.root.set_visible(p.is_some());
            let p = p.clone().unwrap_or_default();
            profile.set_icon(&format!("power-profile-{p}-symbolic"));
            let label = match p.as_str() {
                "power-saver" => "Power Saver",
                "performance" => "Performance",
                _ => "Balanced",
            };
            profile.set(p != "balanced", label);
        }
    });

    let dnd = Tile::new("notifications-disabled-symbolic", "Do Not Disturb", false);
    let s = shell.clone();
    dnd.on_toggle(move |on| s.edit_config(|c| c.notifications.do_not_disturb = on));
    shell.config.subscribe({
        let dnd = dnd.clone();
        move |c| dnd.set(c.notifications.do_not_disturb, "")
    });

    // Place visible tiles two per row, again whenever one shows or hides.
    let tiles: Vec<gtk::Box> = [&wifi, &bt, &vpn, &dark, &profile, &dnd].iter().map(|t| t.root.clone()).collect();
    let layout = {
        let (grid, tiles) = (grid.clone(), tiles.clone());
        move || {
            for t in &tiles {
                if t.parent().is_some() {
                    grid.remove(t);
                }
            }
            for (i, t) in tiles.iter().filter(|t| t.is_visible()).enumerate() {
                grid.attach(t, (i % 2) as i32, (i / 2) as i32, 1, 1);
            }
        }
    };
    layout();
    let layout = std::rc::Rc::new(layout);
    for t in &tiles {
        let layout = layout.clone();
        t.connect_visible_notify(move |_| layout());
    }
    page.append(&grid);
    page
}
