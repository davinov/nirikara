//! Hardware sections: one expander per part of the machine.
//! Its switch adds or removes the part ("a desktop with no battery").
//! Its rows set the part's state. Each change rebuilds the state from the rows.
//! Changes made in the shell (a tile, a slider) flow back into the rows.

use crate::fake;
use adw::prelude::*;
use niri_gtk_shell::shell::Shell;
use niri_shell_services::audio::AudioState;
use niri_shell_services::battery::BatteryState;
use niri_shell_services::network::Primary;
use std::rc::Rc;

type Apply = Rc<dyn Fn()>;

const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];

fn section(title: &str) -> adw::ExpanderRow {
    adw::ExpanderRow::builder().title(title).show_enable_switch(true).enable_expansion(true).expanded(true).build()
}

fn switch_row(title: &str, active: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder().title(title).active(active).build()
}

fn spin_row(title: &str, max: f64, step: f64, value: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(0.0, max, step);
    row.set_title(title);
    row.set_digits(if step < 1.0 { 2 } else { 0 });
    row.set_value(value);
    row
}

fn on_enable(row: &adw::ExpanderRow, f: &Apply) {
    let f = f.clone();
    row.connect_enable_expansion_notify(move |r| {
        // Open again when the part comes back, so its rows are at hand.
        r.set_expanded(r.enables_expansion());
        f();
    });
}

fn on_switch(row: &adw::SwitchRow, f: &Apply) {
    let f = f.clone();
    row.connect_active_notify(move |_| f());
}

fn on_spin(row: &adw::SpinRow, f: &Apply) {
    let f = f.clone();
    row.connect_value_notify(move |_| f());
}

fn battery(shell: &Shell) -> adw::ExpanderRow {
    let row = section("Battery");
    let level = spin_row("Level %", 100.0, 5.0, 72.0);
    let charging = switch_row("Charging", false);
    row.add_row(&level);
    row.add_row(&charging);
    let state = shell.services.battery.state.clone();
    let (r, l, c) = (row.clone(), level.clone(), charging.clone());
    let apply: Apply = Rc::new(move || {
        state.update(if r.enables_expansion() {
            let (percent, charging) = (l.value(), c.is_active());
            BatteryState { present: true, percent, charging, icon: fake::battery_icon(percent, charging) }
        } else {
            BatteryState::default()
        });
    });
    on_enable(&row, &apply);
    on_spin(&level, &apply);
    on_switch(&charging, &apply);
    row
}

/// The Wi-Fi section, plus an "Ethernet Cable" row: both decide the primary connection.
fn network(shell: &Shell) -> (adw::ExpanderRow, adw::SwitchRow) {
    let row = section("Wi-Fi");
    let enabled = switch_row("Enabled", true);
    let connected = switch_row("Connected to “Home”", true);
    let signal = spin_row("Signal %", 100.0, 5.0, 82.0);
    row.add_row(&enabled);
    row.add_row(&connected);
    row.add_row(&signal);
    let cable = switch_row("Ethernet Cable", false);

    let state = shell.services.network.state.clone();
    let (r, e, c, s, w) = (row.clone(), enabled.clone(), connected.clone(), signal.clone(), cable.clone());
    let st = state.clone();
    let apply: Apply = Rc::new(move || {
        let mut n = fake::network();
        n.vpns = st.get().vpns; // the VPN tile may have changed them
        n.wifi_device = r.enables_expansion();
        n.wifi_enabled = n.wifi_device && e.is_active();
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
        st.update(n);
    });
    on_enable(&row, &apply);
    for sw in [&enabled, &connected, &cable] {
        on_switch(sw, &apply);
    }
    on_spin(&signal, &apply);
    // The Wi-Fi tile in quick settings turns the radio on and off.
    state.subscribe(move |n| {
        if n.wifi_device {
            enabled.set_active(n.wifi_enabled);
        }
    });
    (row, cable)
}

fn bluetooth(shell: &Shell) -> adw::ExpanderRow {
    let row = section("Bluetooth");
    let powered = switch_row("Powered", true);
    let headphones = switch_row("Headphones Connected", true);
    row.add_row(&powered);
    row.add_row(&headphones);
    let state = shell.services.bluetooth.state.clone();
    let (r, p, h, st) = (row.clone(), powered.clone(), headphones.clone(), state.clone());
    let apply: Apply = Rc::new(move || {
        if !r.enables_expansion() {
            return st.update(Default::default());
        }
        let mut b = fake::bluetooth();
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
    state.subscribe(move |b| {
        if b.available {
            powered.set_active(b.powered);
            headphones.set_active(b.devices.first().is_some_and(|d| d.connected));
        }
    });
    row
}

fn sound(shell: &Shell) -> adw::ExpanderRow {
    let row = section("Sound");
    let volume = spin_row("Volume", 1.0, 0.05, 0.6);
    let muted = switch_row("Muted", false);
    row.add_row(&volume);
    row.add_row(&muted);
    let state = shell.services.audio.state.clone();
    let (r, v, m, st) = (row.clone(), volume.clone(), muted.clone(), state.clone());
    // Like on the real shell, a change shows the volume OSD.
    let apply: Apply = Rc::new(move || {
        st.update(r.enables_expansion().then(|| AudioState { volume: v.value(), muted: m.is_active() }));
    });
    on_enable(&row, &apply);
    on_spin(&volume, &apply);
    on_switch(&muted, &apply);
    state.subscribe(move |a| {
        if let Some(a) = a {
            volume.set_value(a.volume);
            muted.set_active(a.muted);
        }
    });
    row
}

fn backlight(shell: &Shell) -> adw::ExpanderRow {
    let row = section("Backlight");
    let level = spin_row("Brightness", 1.0, 0.05, 0.8);
    row.add_row(&level);
    let state = shell.services.brightness.level.clone();
    let (r, l, st) = (row.clone(), level.clone(), state.clone());
    let apply: Apply = Rc::new(move || st.update(r.enables_expansion().then(|| l.value())));
    on_enable(&row, &apply);
    on_spin(&level, &apply);
    state.subscribe(move |v| {
        if let Some(v) = v {
            level.set_value(*v);
        }
    });
    row
}

fn power_profiles(shell: &Shell) -> adw::ExpanderRow {
    let row = section("Power Profiles");
    let profile = adw::ComboRow::builder().title("Profile").model(&gtk::StringList::new(&PROFILES)).selected(1).build();
    row.add_row(&profile);
    let state = shell.services.power_profiles.active.clone();
    let (r, p, st) = (row.clone(), profile.clone(), state.clone());
    let apply: Apply =
        Rc::new(move || st.update(r.enables_expansion().then(|| PROFILES[p.selected() as usize].to_string())));
    on_enable(&row, &apply);
    let a = apply.clone();
    profile.connect_selected_notify(move |_| a());
    // The Power Mode tile cycles the profiles.
    state.subscribe(move |v| {
        if let Some(i) = v.as_deref().and_then(|v| PROFILES.iter().position(|p| *p == v)) {
            profile.set_selected(i as u32);
        }
    });
    row
}

pub fn group(shell: &Shell) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder()
        .title("Hardware")
        .description("Switch a part off to see a machine without it")
        .build();
    let (wifi, cable) = network(shell);
    g.add(&battery(shell));
    g.add(&wifi);
    g.add(&cable);
    g.add(&bluetooth(shell));
    g.add(&sound(shell));
    g.add(&backlight(shell));
    g.add(&power_profiles(shell));
    g
}
