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
                let g = gamma::Fade::new(g);
                let gs = g.clone();
                shell.config.subscribe(move |c| gs.set(c.night_light.on.then_some(c.night_light.temperature)));
                nirikara_core::on_drop(move || g.stop());
            }
            // No tile when niri cannot set the gamma.
            Err(e) => return eprintln!("night light: {e}"),
        }
        schedule(shell);
    }
    let (s, s2) = (shell.clone(), shell.clone());
    reg.find_toggle(
        "Night Light",
        "warm color temperature blue",
        "night-light-symbolic",
        move || Some(s.config.get().night_light.on),
        move |on| s2.edit_config(|c| c.night_light.on = on),
    );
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
    // The last schedule and when it was checked, to act only on a change.
    let last: Rc<Cell<Option<((Schedule, u32, u32), i64)>>> = Rc::default();
    let check = Rc::new(move |shell: &Weak<Shell>| {
        let Some(shell) = shell.upgrade() else { return };
        let c = shell.config.get().night_light;
        let key = (c.schedule, c.from, c.to);
        let clock = sun::clock();
        let before = last.replace(Some((key, clock)));
        let Some(window) = sun::window(&c) else { return };
        let inside = window.contains(sun::now());
        // A new schedule, or a start or an end since the last check, even
        // one missed during a suspend.
        let changed = match before {
            Some((k, then)) if k == key => window.crossed(then, clock),
            _ => true,
        };
        if changed && c.on != inside {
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
    let (value, slider) = temperature_rows(c.temperature, p.set(|c, v: u32| c.night_light.temperature = v));
    p.row("shell", "Night Light", &value);
    p.row("shell", "Night Light", &slider);
}

/// The slider's range, like GNOME's.
const MIN: f64 = 1700.0;
const MAX: f64 = 4700.0;
/// Marks on the slider. A drag near one stops on it.
const PRESETS: [u32; 4] = [2000, 2700, 3400, 4100];

/// Two rows: the value in kelvin, with a swatch of the color, that you can
/// type; and a slider over the colors, warmer to the left, like GNOME's.
fn temperature_rows(kelvin: u32, on_change: impl Fn(u32) + 'static) -> (adw::SpinRow, gtk::ListBoxRow) {
    slider_css();
    let swatch = gtk::DrawingArea::builder().content_width(20).content_height(20).valign(gtk::Align::Center).build();
    let value = adw::SpinRow::with_range(MIN, MAX, 100.0);
    value.set_title("Color Temperature");
    value.set_subtitle("Lower is warmer");
    value.set_numeric(false);
    value.add_prefix(&swatch);
    value.connect_output(|r| {
        r.set_text(&format!("{} K", r.value().round()));
        true
    });
    // Reads "2700", "2700 K" or "2700K".
    value.connect_input(|r| Some(r.text().trim().trim_end_matches(['K', 'k']).trim().parse::<f64>().map_err(|_| ())));
    value.set_value(kelvin.into());

    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, MIN, MAX, 100.0);
    scale.add_css_class("night-light");
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    for k in PRESETS {
        scale.add_mark(k.into(), gtk::PositionType::Bottom, Some(&format!("{k} K")));
    }
    scale.set_value(kelvin.into());
    nirikara_core::widgets::name(&scale, "Color Temperature");
    // A drag stops on a mark when it comes near. Keys and typed values do not snap.
    scale.connect_change_value(|s, scroll, v| {
        s.set_value(snap(v, scroll == gtk::ScrollType::Jump));
        gtk::glib::Propagation::Stop
    });
    let v = value.clone();
    scale.connect_value_changed(move |s| v.set_value(s.value()));

    let current = Rc::new(Cell::new(kelvin));
    let c = current.clone();
    swatch.set_draw_func(move |_, cr, w, h| {
        let [r, g, b] = gamma::rgb(c.get());
        let (w, h) = (w as f64, h as f64);
        cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0 - 0.5, 0.0, std::f64::consts::TAU);
        cr.set_source_rgb(r, g, b);
        let _ = cr.fill_preserve();
        // A thin edge, so the swatch shows on a light background too.
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.2);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    let (s, sw) = (scale.clone(), swatch.clone());
    value.connect_value_notify(move |r| {
        let k = r.value().round() as u32;
        s.set_value(k.into());
        current.set(k);
        sw.queue_draw();
        on_change(k);
    });

    let slider = gtk::ListBoxRow::builder().activatable(false).selectable(false).focusable(false).child(&scale).build();
    scale.set_margin_top(12);
    scale.set_margin_bottom(6);
    scale.set_margin_start(12);
    scale.set_margin_end(12);
    (value, slider)
}

/// A slider value in steps of 50 K. On a drag, it stops on a preset within 100 K.
fn snap(v: f64, drag: bool) -> f64 {
    let v = ((v / 50.0).round() * 50.0).clamp(MIN, MAX);
    let near = PRESETS.iter().map(|&p| p as f64).find(|p| (p - v).abs() <= 100.0);
    near.filter(|_| drag).unwrap_or(v)
}

/// The slider's track shows the colors, from MIN to MAX. Once per process.
fn slider_css() {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    let Some(display) = gtk::gdk::Display::default() else { return };
    if DONE.replace(true) {
        return;
    }
    let stops: Vec<String> = (0..=6)
        .map(|i| {
            let [r, g, b] = gamma::rgb((MIN + (MAX - MIN) * i as f64 / 6.0) as u32);
            format!("rgb({:.0}, {:.0}, {:.0})", r * 255.0, g * 255.0, b * 255.0)
        })
        .collect();
    let css = gtk::CssProvider::new();
    css.load_from_string(&format!(
        "scale.night-light trough {{ min-height: 10px; border-radius: 5px; background-image: linear-gradient(to right, {}); box-shadow: inset 0 0 0 1px alpha(black, 0.1); }} \
         scale.night-light highlight {{ background: none; }}",
        stops.join(", ")
    ));
    gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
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

#[cfg(test)]
mod tests {
    use super::snap;

    #[test]
    fn a_drag_stops_on_presets() {
        assert_eq!(snap(2790.0, true), 2700.0);
        assert_eq!(snap(2610.0, true), 2700.0);
        assert_eq!(snap(2950.0, true), 2950.0);
        // Keys step past a preset.
        assert_eq!(snap(2800.0, false), 2800.0);
        assert_eq!(snap(9000.0, true), 4700.0);
    }
}
