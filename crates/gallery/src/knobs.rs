//! Knobs: controls that change the fake data while a story runs.

use crate::fake;
use adw::prelude::*;
use niri_gtk_shell::shell::Shell;
use std::rc::Rc;

fn switch(title: &str, active: bool, f: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    row.connect_active_notify(move |r| f(r.is_active()));
    row
}

fn spin(title: &str, min: f64, max: f64, step: f64, value: f64, f: impl Fn(f64) + 'static) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    row.set_value(value);
    row.connect_value_notify(move |r| f(r.value()));
    row
}

fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    rows.iter().for_each(|r| g.add(*r));
    g
}

pub fn panel(shell: &Rc<Shell>) -> gtk::Widget {
    let s = &shell.services;
    let page = adw::PreferencesPage::builder().width_request(340).build();

    // Light/dark for this window only: the fake service drives the app's style manager.
    let style = adw::StyleManager::default();
    s.appearance.dark.subscribe(move |dark| {
        style.set_color_scheme(if *dark { adw::ColorScheme::ForceDark } else { adw::ColorScheme::ForceLight });
    });
    let appearance = s.appearance.clone();
    let dark = switch("Dark Style", s.appearance.dark.get(), move |on| appearance.set_dark(on));
    // Follow the tile in quick settings too. Setting the same value again does nothing.
    let row = dark.clone();
    s.appearance.dark.subscribe(move |on| row.set_active(*on));
    let config = shell.config.clone();
    let opacity = spin("Pill Opacity", 0.0, 1.0, 0.05, config.get().appearance.opacity, move |v| {
        let mut c = config.get();
        c.appearance.opacity = v;
        config.update(c);
    });
    opacity.set_digits(2);
    page.add(&group("Appearance", &[dark.upcast_ref(), opacity.upcast_ref()]));

    let battery = s.battery.state.clone();
    let b = battery.clone();
    let level = spin("Battery %", 0.0, 100.0, 5.0, battery.get().percent, move |v| {
        let mut st = b.get();
        st.percent = v;
        st.icon = fake::battery_icon(v, st.charging);
        b.update(st);
    });
    let charging = switch("Charging", battery.get().charging, move |on| {
        let mut st = battery.get();
        st.charging = on;
        st.icon = fake::battery_icon(st.percent, on);
        battery.update(st);
    });
    page.add(&group("Battery", &[level.upcast_ref(), charging.upcast_ref()]));

    // Changing these shows the OSD, like on the real shell.
    let audio = s.audio.clone();
    let volume = spin("Volume", 0.0, 1.0, 0.05, 0.6, move |v| audio.set_volume(v));
    volume.set_digits(2);
    let audio = s.audio.clone();
    let mute = switch("Muted", false, move |_| audio.toggle_mute());
    let light = s.brightness.clone();
    let brightness = spin("Brightness", 0.0, 1.0, 0.05, 0.8, move |v| light.set(v));
    brightness.set_digits(2);
    page.add(&group("Sound and Screen", &[volume.upcast_ref(), mute.upcast_ref(), brightness.upcast_ref()]));

    let net = s.network.clone();
    let wifi = switch("Wi-Fi", true, move |on| net.set_wifi_enabled(on));
    let row = wifi.clone();
    s.network.state.subscribe(move |st| row.set_active(st.wifi_enabled));
    let bt = s.bluetooth.clone();
    let bluetooth = switch("Bluetooth", true, move |on| bt.set_powered(on));
    let row = bluetooth.clone();
    s.bluetooth.state.subscribe(move |st| row.set_active(st.powered));
    page.add(&group("Network", &[wifi.upcast_ref(), bluetooth.upcast_ref()]));

    let niri = s.niri.state.clone();
    let workspaces = spin("Workspaces", 0.0, 9.0, 1.0, 4.0, move |v| niri.update(fake::workspaces(v as u8)));
    page.add(&group("Wings", &[workspaces.upcast_ref()]));

    let config = shell.config.clone();
    let dnd = switch("Do Not Disturb", false, move |on| {
        let mut c = config.get();
        c.notifications.do_not_disturb = on;
        config.update(c);
    });
    let n = s.notifications.clone();
    let clear = adw::ButtonRow::builder().title("Clear All").build();
    clear.connect_activated(move |_| n.clear());
    page.add(&group("Notifications", &[dnd.upcast_ref(), clear.upcast_ref()]));

    page.upcast()
}
