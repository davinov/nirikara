//! Battery, through UPower: an icon and a percentage in the island,
//! and the same in the quick settings header.

mod service;

pub use service::*;

use adw::prelude::*;
use niri_shell_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use niri_shell_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "battery", title: "Battery", icon: "battery-full-symbolic", description: "The battery icon and level in the island.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let battery = Battery::new();
    if niri_shell_core::is_fake() {
        gallery(&battery, reg);
    }

    let b = battery.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::new();
        let label = gtk::Label::new(None);
        let row = gtk::Box::builder().spacing(8).build();
        row.append(&icon);
        row.append(&label);
        b.state.subscribe(move |b| {
            icon.set_visible(b.present);
            icon.set_icon_name(Some(&b.icon));
            label.set_visible(b.present);
            label.set_label(&format!("{:.0}%", b.percent));
        });
        row.upcast()
    });

    reg.quick_header(move |_| {
        let icon = gtk::Image::new();
        let label = gtk::Label::builder().xalign(0.0).css_classes(["heading"]).build();
        let row = gtk::Box::builder().spacing(8).build();
        row.append(&icon);
        row.append(&label);
        battery.state.subscribe(move |b| {
            label.set_label(&if b.present { format!("{:.0} %", b.percent) } else { String::new() });
            icon.set_icon_name(Some(&b.icon));
            icon.set_visible(b.present);
        });
        row.upcast()
    });
}

fn icon_name(percent: f64, charging: bool) -> String {
    let level = (percent / 10.0).round() as u32 * 10;
    format!("battery-level-{level}{}-symbolic", if charging { "-charging" } else { "" })
}

/// Gallery: a battery section.
fn gallery(battery: &Rc<Battery>, reg: &mut Registry) {
    battery.state.set(BatteryState { present: true, percent: 72.0, charging: false, icon: icon_name(72.0, false) });
    let row = section("Battery");
    let level = spin_row("Level %", 100.0, 5.0, 72.0);
    let charging = switch_row("Charging", false);
    row.add_row(&level);
    row.add_row(&charging);
    let (r, l, c, st) = (row.clone(), level.clone(), charging.clone(), battery.state.clone());
    let apply: Apply = Rc::new(move || {
        st.update(if r.enables_expansion() {
            let (percent, charging) = (l.value(), c.is_active());
            BatteryState { present: true, percent, charging, icon: icon_name(percent, charging) }
        } else {
            BatteryState::default()
        });
    });
    on_enable(&row, &apply);
    on_spin(&level, &apply);
    on_switch(&charging, &apply);
    reg.gallery_row("hardware", "", &row);
}
