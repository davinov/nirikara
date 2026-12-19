//! Battery, through UPower: an icon and a percentage in the island,
//! and the same in the quick settings header. The header opens a page with
//! more details.

mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

const PAGE: &str = "battery";

pub const MODULE: Module = Module { id: "battery", title: "Battery", icon: "battery-full-symbolic", description: "The battery icon and level in the island, and a page with its history and power use.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("battery/style.css"));
    let battery = Battery::new();
    if nirikara_core::is_fake() {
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

    let b = battery.clone();
    reg.quick_header(move |ctx| {
        let icon = gtk::Image::new();
        let label = gtk::Label::builder().xalign(0.0).css_classes(["heading"]).build();
        let row = gtk::Box::builder().spacing(8).build();
        row.append(&icon);
        row.append(&label);
        let button = gtk::Button::builder().child(&row).css_classes(["flat"]).tooltip_text("Battery Details").build();
        let open = ctx.quick_page_opener(PAGE);
        button.connect_clicked(move |_| open());
        let btn = button.clone();
        b.state.subscribe(move |b| {
            label.set_label(&format!("{:.0} %", b.percent));
            nirikara_core::widgets::name(&btn, &format!("Battery Details, {:.0} %", b.percent));
            icon.set_icon_name(Some(&b.icon));
            btn.set_visible(b.present);
        });
        button.upcast()
    });

    reg.quick_page(PAGE, move |ctx| crate::with_settings_link(page::page(&battery, ctx.quick_page_opener("main")), ctx, "Power Settings", "power"));
}

fn icon_name(percent: f64, charging: bool) -> String {
    let level = (percent / 10.0).round() as u32 * 10;
    format!("battery-level-{level}{}-symbolic", if charging { "-charging" } else { "" })
}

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
    }
}

/// Gallery: the last 6 hours, ending at `percent`. Down to 18 %, charged to
/// 100 % on the desk, then on battery again, and charging now if `charging`.
fn fake_history(percent: f64, charging: bool) -> Vec<Point> {
    let now = gtk::glib::real_time() / 1_000_000;
    let at = |hours_ago: f64, v: f64| (now - (hours_ago * 3600.0) as i64, v);
    vec![at(6.2, 46.0), at(5.5, 34.0), at(4.6, 18.0), at(4.0, 52.0), at(3.4, 86.0), at(3.0, 100.0), at(2.6, 100.0), at(1.4, 88.0), at(0.4, percent + if charging { -8.0 } else { 4.0 })]
}

/// Gallery: a battery section, and the battery page's stories.
fn gallery(battery: &Rc<Battery>, reg: &mut Registry) {
    battery.state.set(sample(72.0, false));
    battery.history.set(fake_history(72.0, false));
    let story = |reg: &mut Registry, name, percent, charging, history: bool| {
        let b = battery.clone();
        reg.gallery_story(name, move |i| {
            b.state.update(sample(percent, charging));
            b.history.update(if history { fake_history(percent, charging) } else { Vec::new() });
            i.open_quick(PAGE);
        });
    };
    story(reg, "Battery", 72.0, false, true);
    story(reg, "Battery: charging", 64.0, true, true);
    story(reg, "Battery: no history", 72.0, false, false);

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
