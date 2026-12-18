//! Night Light: a quick settings tile that makes every screen warmer, like
//! GNOME's. The settings set the temperature and a schedule: sunset to
//! sunrise, or fixed times. The schedule turns it on and off at the start and
//! the end; the tile still works in between.

mod gamma;
mod sun;

use adw::prelude::*;
use nirikara_config::{NightLight, Schedule};
use nirikara_core::prefs::Prefs;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::cell::Cell;
use std::rc::{Rc, Weak};
use sun::Window;

pub const MODULE: Module = Module { id: "night_light", title: "Night Light", icon: "night-light-symbolic", description: "A Night Light tile in quick settings. It makes the screens warmer, by hand or on a schedule.", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if nirikara_core::is_fake() {
        let s = shell.clone();
        reg.gallery_story("Night light", move |i| {
            s.edit_config(|c| c.night_light.on = true);
            i.open_quick("main");
        });
        let s = shell.clone();
        reg.gallery_story("Night light on a schedule", move |i| {
            s.edit_config(|c| c.night_light = NightLight { on: true, schedule: Schedule::Times, ..NightLight::default() });
            i.open_quick("main");
        });
    } else {
        match gamma::Gamma::start() {
            Ok(g) => {
                let g = Rc::new(g);
                let gs = g.clone();
                shell.config.subscribe(move |c| gs.set(c.night_light.on.then_some(c.night_light.temperature)));
                nirikara_core::on_drop(move || g.stop());
            }
            // No tile when niri cannot set the gamma.
            Err(e) => return eprintln!("night light: {e}"),
        }
        schedule(shell);
    }
    let s = shell.clone();
    reg.quick_tile(move |_| {
        let tile = Tile::new("night-light-symbolic", "Night Light", false);
        let sh = s.clone();
        tile.on_toggle(move |on| sh.edit_config(|c| c.night_light.on = on));
        let t = tile.clone();
        s.config.subscribe(move |c| t.set(c.night_light.on, &subtitle(&c.night_light)));
        tile.root.upcast()
    });
}

/// "Until 06:00" while on, "From 20:00" while off. Empty with no schedule.
fn subtitle(c: &NightLight) -> String {
    match sun::window(c) {
        Some(Window::Between(_, to)) if c.on => format!("Until {}", sun::hhmm(to)),
        Some(Window::Between(from, _)) => format!("From {}", sun::hhmm(from)),
        _ => String::new(),
    }
}

/// Turns Night Light on when the schedule starts, and off when it ends. It
/// checks every 30 s, so it also catches up after a suspend. In between, the
/// tile wins.
fn schedule(shell: &Rc<Shell>) {
    // The last schedule and whether it was on then, to act only on a change.
    let last: Rc<Cell<Option<((Schedule, u32, u32), bool)>>> = Rc::default();
    let check = Rc::new(move |shell: &Weak<Shell>| {
        let Some(shell) = shell.upgrade() else { return };
        let c = shell.config.get().night_light;
        let key = (c.schedule, c.from, c.to);
        let Some(window) = sun::window(&c) else { return last.set(Some((key, false))) };
        let inside = window.contains(sun::now());
        // A start, an end, or a new schedule.
        if last.replace(Some((key, inside))) != Some((key, inside)) && c.on != inside {
            shell.edit_config(|c| c.night_light.on = inside);
        }
    });
    let (weak, ch) = (Rc::downgrade(shell), check.clone());
    nirikara_core::spawn(async move {
        loop {
            ch(&weak);
            gtk::glib::timeout_future_seconds(30).await;
        }
    });
    // After a settings change, outside of the config's own update.
    let weak = Rc::downgrade(shell);
    shell.config.subscribe(move |_| {
        let (w, ch) = (weak.clone(), check.clone());
        nirikara_core::spawn(async move { ch(&w) });
    });
}

fn prefs(p: &mut Prefs) {
    let c = p.config.night_light.clone();

    // Like GNOME's slider: warmer to the left.
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1700.0, 4700.0, 100.0);
    scale.set_value(c.temperature.into());
    scale.set_hexpand(true);
    scale.set_valign(gtk::Align::Center);
    scale.set_width_request(220);
    scale.add_mark(2700.0, gtk::PositionType::Bottom, None);
    let set = p.set(|c, v: f64| c.night_light.temperature = (v / 100.0).round() as u32 * 100);
    scale.connect_value_changed(move |s| set(s.value()));
    let temperature = adw::ActionRow::builder().title("Color Temperature").subtitle("Warmer to the left").build();
    temperature.add_suffix(&scale);
    nirikara_core::widgets::name(&scale, "Color Temperature");
    p.row("shell", "Night Light", &temperature);

    const SCHEDULES: [(Schedule, &str); 3] = [(Schedule::Manual, "Manual"), (Schedule::Sunset, "Sunset to Sunrise"), (Schedule::Times, "Set Times")];
    let schedule = adw::ComboRow::builder()
        .title("Schedule")
        .model(&gtk::StringList::new(&SCHEDULES.map(|s| s.1)))
        .selected(SCHEDULES.iter().position(|s| s.0 == c.schedule).unwrap_or(0) as u32)
        .build();
    let from = time_row("Turns On", c.from, p.set(|c, v: u32| c.night_light.from = v));
    let to = time_row("Turns Off", c.to, p.set(|c, v: u32| c.night_light.to = v));
    let set = p.set(|c, i: u32| c.night_light.schedule = SCHEDULES.get(i as usize).map_or(Schedule::Manual, |s| s.0));
    let (f, t, sch) = (from.clone(), to.clone(), schedule.clone());
    let show = move |kind: Schedule| {
        f.set_visible(kind == Schedule::Times);
        t.set_visible(kind == Schedule::Times);
        sch.set_subtitle(&match kind {
            Schedule::Manual => "Only the quick settings tile turns it on and off".into(),
            Schedule::Times => "The tile still turns it on and off in between".into(),
            Schedule::Sunset => match sun::place() {
                Some(place) => {
                    let c = NightLight { schedule: Schedule::Sunset, ..NightLight::default() };
                    match sun::window(&c) {
                        Some(Window::Between(set, rise)) => format!("Today {} to {}, in {}", sun::hhmm(set), sun::hhmm(rise), city(&place.zone)),
                        Some(Window::Always) => format!("No sunrise today in {}: on all day", city(&place.zone)),
                        _ => format!("No sunset today in {}", city(&place.zone)),
                    }
                }
                None => format!("Your time zone has no known place: {} to {}", sun::hhmm(c.from), sun::hhmm(c.to)),
            },
        });
    };
    show(c.schedule);
    schedule.connect_selected_notify(move |r| {
        let kind = SCHEDULES.get(r.selected() as usize).map_or(Schedule::Manual, |s| s.0);
        set(r.selected());
        show(kind);
    });
    p.row("shell", "Night Light", &schedule);
    p.row("shell", "Night Light", &from);
    p.row("shell", "Night Light", &to);
}

/// "Europe/New_York" → "New York".
fn city(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

/// A time of day, in steps of 15 minutes, shown as "20:00".
fn time_row(title: &str, minutes: u32, on_change: impl Fn(u32) + 'static) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(0.0, 24.0 * 60.0 - 15.0, 15.0);
    row.set_title(title);
    row.set_wrap(true);
    row.set_numeric(false);
    row.connect_output(|r| {
        r.set_text(&sun::hhmm(r.value() as u32));
        true
    });
    // Reads "7:30", "07:30" or "7".
    row.connect_input(|r| {
        let text = r.text();
        let mut parts = text.trim().split(':');
        let h: u32 = parts.next()?.trim().parse().ok()?;
        let m: u32 = parts.next().map_or(Some(0), |m| m.trim().parse().ok())?;
        (h < 24 && m < 60).then(|| Ok((h * 60 + m) as f64))
    });
    row.set_value(minutes.into());
    row.connect_value_notify(move |r| on_change(r.value() as u32));
    row
}
