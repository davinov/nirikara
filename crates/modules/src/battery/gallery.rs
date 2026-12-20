//! Gallery: a battery on fake data, and the battery page's stories.

use super::{Battery, BatteryState, PAGE, Peripheral, Point, icon_name};
use crate::power_profiles::PowerProfiles;
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use std::rc::Rc;

/// Gallery: a battery on fake data, discharging or charging.
fn sample(percent: f64, charging: bool) -> BatteryState {
    BatteryState {
        present: true,
        percent,
        charging,
        full: charging && percent >= 100.0,
        icon: icon_name(percent, charging),
        rate: if charging { 41.5 } else { 8.4 },
        time_to_empty: if charging { 0 } else { (percent * 160.0) as i64 },
        time_to_full: if charging { ((100.0 - percent) * 70.0) as i64 } else { 0 },
        capacity: 91.0,
        // Like UPower's defaults: low at 10 %, critical at 3 %.
        warning_level: match percent {
            _ if charging => 1,
            p if p <= 3.0 => 4,
            p if p <= 10.0 => 3,
            _ => 1,
        },
        charge_limit_supported: false,
        charge_limit: false,
    }
}

/// Gallery: the last 6 hours, ending at `percent`. Down to 18 %, charged to
/// 100 % on the desk, then on battery again, and charging now if `charging`.
fn fake_history(percent: f64, charging: bool) -> Vec<Point> {
    let now = gtk::glib::real_time() / 1_000_000;
    let at = |hours_ago: f64, v: f64| (now - (hours_ago * 3600.0) as i64, v);
    vec![at(6.2, 46.0), at(5.5, 34.0), at(4.6, 18.0), at(4.0, 52.0), at(3.4, 86.0), at(3.0, 100.0), at(2.6, 100.0), at(1.4, 88.0), at(0.4, percent + if charging { -8.0 } else { 4.0 })]
}

/// Gallery: a mouse and a keyboard with a USB receiver, the keyboard low.
fn fake_peripherals() -> Vec<Peripheral> {
    let device = |path: &str, name: &str, icon: &str, percent| Peripheral { path: path.into(), name: name.into(), icon: icon.into(), percent };
    vec![
        device("/mouse", "MX Master 3S", "input-mouse-symbolic", 85.0),
        device("/keyboard", "MX Keys Mini", "input-keyboard-symbolic", 15.0),
    ]
}

/// Gallery: a battery section, the battery page's stories, and the low battery notifications.
pub fn add(battery: &Rc<Battery>, profiles: &PowerProfiles, reg: &mut Registry) {
    profiles.active.set(Some("balanced".into()));
    battery.state.set(sample(72.0, false));
    battery.history.set(fake_history(72.0, false));
    let story = |reg: &mut Registry, name, percent, charging, history: bool| {
        let b = battery.clone();
        reg.gallery_story(name, move |i| {
            b.state.update(sample(percent, charging));
            b.history.update(if history { fake_history(percent, charging) } else { Vec::new() });
            b.peripherals.update(Vec::new());
            i.open_quick(PAGE);
        });
    };
    story(reg, "Battery", 72.0, false, true);
    story(reg, "Battery: charging", 64.0, true, true);
    story(reg, "Battery: no history", 72.0, false, false);
    let b = battery.clone();
    reg.gallery_story("Battery: wireless devices", move |i| {
        b.state.update(sample(72.0, false));
        b.history.update(fake_history(72.0, false));
        b.peripherals.update(fake_peripherals());
        i.open_quick(PAGE);
    });
    let b = battery.clone();
    reg.gallery_story("Battery: devices only", move |i| {
        b.state.update(BatteryState::default());
        b.history.update(Vec::new());
        b.peripherals.update(fake_peripherals());
        i.open_quick(PAGE);
    });
    for (name, percent) in [("Island: battery low", 9.0), ("Island: battery critical", 3.0)] {
        let b = battery.clone();
        reg.gallery_story(name, move |_| b.state.update(sample(percent, false)));
    }
    for (name, on) in [("Battery: charge limit off", false), ("Battery: charge limit on", true)] {
        let b = battery.clone();
        reg.gallery_story(name, move |i| {
            b.state.update(BatteryState { charge_limit_supported: true, charge_limit: on, ..sample(72.0, false) });
            b.history.update(fake_history(72.0, false));
            b.peripherals.update(Vec::new());
            i.open_quick(PAGE);
        });
    }

    let row = section("Battery");
    let level = spin_row("Level %", 100.0, 5.0, 72.0);
    let charging = switch_row("Charging", false);
    row.add_row(&level);
    row.add_row(&charging);
    let (r, l, c, st) = (row.clone(), level.clone(), charging.clone(), battery.state.clone());
    let apply: Apply = Rc::new(move || {
        st.update(if r.enables_expansion() { sample(l.value(), c.is_active()) } else { BatteryState::default() });
    });
    on_enable(&row, &apply);
    on_spin(&level, &apply);
    on_switch(&charging, &apply);
    reg.gallery_row("hardware", "", &row);
}
