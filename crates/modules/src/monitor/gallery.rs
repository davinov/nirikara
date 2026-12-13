//! Gallery: knobs for the fake readings the Monitor page shows.

use super::sample::{App, Reading};
use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_spin, on_switch, spin_row, switch_row};
use nirikara_core::{Observable, Registry};
use std::rc::Rc;

/// Busy apps the knob picks from, busiest first.
const APPS: [(&str, &str, f64); 3] = [("Firefox", "firefox", 18.0), ("Text Editor", "org.gnome.TextEditor", 9.0), ("Music", "audio-x-generic", 4.0)];

/// A busy afternoon.
pub fn reading() -> Reading {
    Reading {
        cpu: 41.0,
        cores: 16,
        mem_used: 6_100_000_000,
        mem_total: 16_000_000_000,
        temp: Some(52.0),
        net_down: 2_400_000.0,
        net_up: 120_000.0,
        disk_free: 142_000_000_000,
        disk_total: 512_000_000_000,
        battery_watts: Some(9.8),
        battery_hours: Some(4.33),
        apps: APPS.iter().map(|&(name, icon, cpu)| App { name: name.into(), icon: Some(icon.into()), cpu, pids: vec![1] }).collect(),
    }
}

pub fn add(reading: &Rc<Observable<Reading>>, reg: &mut Registry) {
    let r = super::gallery::reading();
    let pct = |used: u64, total: u64| (used as f64 / total as f64 * 100.0).round();
    let row = adw::ExpanderRow::builder().title("System Load").build();
    let cpu = spin_row("CPU %", 100.0, 1.0, r.cpu);
    let mem = spin_row("Memory %", 100.0, 1.0, pct(r.mem_used, r.mem_total));
    let heat = spin_row("Heat °C", 110.0, 1.0, r.temp.unwrap_or(0.0));
    heat.set_subtitle("0: no sensor");
    let disk = spin_row("Disk Used %", 100.0, 1.0, pct(r.disk_total - r.disk_free, r.disk_total));
    let apps = spin_row("Busy Apps", APPS.len() as f64, 1.0, APPS.len() as f64);
    let battery = switch_row("On Battery", true);
    for spin in [&cpu, &mem, &heat, &disk, &apps] {
        row.add_row(spin);
    }
    row.add_row(&battery);
    let st = reading.clone();
    let (c, m, h, d, a, b) = (cpu.clone(), mem.clone(), heat.clone(), disk.clone(), apps.clone(), battery.clone());
    let apply: Apply = Rc::new(move || {
        let mut r = super::gallery::reading();
        r.cpu = c.value();
        r.mem_used = (r.mem_total as f64 * m.value() / 100.0) as u64;
        r.temp = (h.value() > 0.0).then(|| h.value());
        r.disk_free = (r.disk_total as f64 * (1.0 - d.value() / 100.0)) as u64;
        r.apps.truncate(a.value() as usize);
        if !b.is_active() {
            (r.battery_watts, r.battery_hours) = (None, None);
        }
        st.update(r);
    });
    for spin in [&cpu, &mem, &heat, &disk, &apps] {
        on_spin(spin, &apply);
    }
    on_switch(&battery, &apply);
    reg.gallery_row("hardware", "", &row);
}
