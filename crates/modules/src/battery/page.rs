//! Battery sub-page: the level and what it does now, a graph of the last
//! hours, the power in or out, the battery's health and its charge limit.
//! Then the wireless devices and their level.

use super::{Battery, BatteryState, HISTORY_SECS, Point};
use adw::prelude::*;
use nirikara_core::widgets;
use std::cell::RefCell;
use std::rc::Rc;

pub fn page(battery: &Rc<Battery>, back: impl Fn() + 'static) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Battery", back, None));

    let level = gtk::Label::builder().css_classes(["title-1", "numeric"]).xalign(0.0).build();
    let status = gtk::Label::builder().css_classes(["dim-label"]).xalign(0.0).wrap(true).build();
    let top = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_start(4).build();
    top.append(&level);
    top.append(&status);
    // The laptop's battery. A desktop has none: then the page only lists the devices.
    let own = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    own.append(&top);
    page.append(&own);

    let graph = Graph::new();
    own.append(&graph.root);

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).margin_top(4).build();
    let power = value_row(&list, "Power Use");
    let health = value_row(&list, "Health");
    health.0.set_subtitle("Full charge, compared to when new");
    let limit = adw::SwitchRow::builder().title("Limit Charge").subtitle("Stop charging early to keep the battery healthy").build();
    list.append(&limit);
    let b = battery.clone();
    limit.connect_active_notify(move |row| {
        // The state sets the switch too: act only when the user moved it.
        if row.is_active() != b.state.get().charge_limit {
            // Wait for UPower before the next change: a second click would race the first.
            row.set_sensitive(false);
            let r = row.clone();
            b.set_charge_limit(row.is_active(), move || r.set_sensitive(true));
        }
    });
    own.append(&list);

    let devices_title = gtk::Label::builder().label("Devices").css_classes(["heading"]).xalign(0.0).margin_top(4).build();
    let devices = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    page.append(&devices_title);
    page.append(&devices);
    battery.peripherals.subscribe(move |list| {
        devices.remove_all();
        for d in list {
            let row = adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&d.name)).build();
            row.add_prefix(&gtk::Image::from_icon_name(&d.icon));
            row.add_suffix(&super::level_badge(d.percent));
            devices.append(&row);
        }
        devices_title.set_visible(!list.is_empty());
        devices.set_visible(!list.is_empty());
    });

    // Read the history each time the page opens: UPower adds a point every few minutes.
    let b = battery.clone();
    page.connect_map(move |_| b.load_history());

    let (g, l) = (graph.clone(), list.clone());
    battery.state.subscribe(move |b: &BatteryState| {
        own.set_visible(b.present);
        level.set_label(&format!("{:.0} %", b.percent));
        status.set_label(&status_text(b));
        power.0.set_title(if b.charging { "Charging Power" } else { "Power Use" });
        power.1.set_label(&format!("{:.1} W", b.rate));
        power.0.set_visible(b.rate > 0.0 && !b.full);
        health.1.set_label(&format!("{:.0} %", b.capacity));
        health.0.set_visible(b.capacity > 0.0);
        limit.set_active(b.charge_limit);
        limit.set_visible(b.charge_limit_supported);
        l.set_visible(power.0.is_visible() || health.0.is_visible() || limit.is_visible());
        g.set_now(b.percent);
    });
    let g = graph.clone();
    battery.history.subscribe(move |h| g.set_history(h));
    page
}

/// An action row with a value on the right.
fn value_row(list: &gtk::ListBox, title: &str) -> (adw::ActionRow, gtk::Label) {
    let row = adw::ActionRow::builder().title(title).build();
    let value = gtk::Label::builder().css_classes(["numeric", "dim-label"]).build();
    row.add_suffix(&value);
    list.append(&row);
    (row, value)
}

/// "Charging, full in 1 h 20 min", or "3 h 10 min left".
fn status_text(b: &BatteryState) -> String {
    match (b.full, b.charging) {
        (true, _) if b.percent >= 99.0 => "Fully Charged".into(),
        (true, _) => "Plugged In, Not Charging".into(),
        (false, true) if b.time_to_full > 0 => format!("Charging, full in {}", duration(b.time_to_full)),
        (false, true) => "Charging".into(),
        (false, false) if b.time_to_empty > 0 => format!("{} left", duration(b.time_to_empty)),
        (false, false) => "On Battery".into(),
    }
}

/// "1 h 20 min", "45 min".
fn duration(secs: i64) -> String {
    let mins = (secs + 30) / 60;
    match (mins / 60, mins % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// The level over the last hours: a line with a light fill, in the accent color.
#[derive(Clone)]
struct Graph {
    root: gtk::Box,
    area: gtk::DrawingArea,
    history: Rc<RefCell<Vec<Point>>>,
    now: Rc<RefCell<f64>>,
}

impl Graph {
    fn new() -> Self {
        let history: Rc<RefCell<Vec<Point>>> = Rc::default();
        let now = Rc::new(RefCell::new(0.0));
        let area = gtk::DrawingArea::builder().content_height(110).hexpand(true).build();
        let (h, n) = (history.clone(), now.clone());
        area.set_draw_func(move |a, cr, width, height| {
            let (w, ht) = (f64::from(width), f64::from(height));
            let fg = a.color();
            // Lines at 0, 50 and 100 %.
            cr.set_source_rgba(fg.red().into(), fg.green().into(), fg.blue().into(), 0.1);
            cr.set_line_width(1.0);
            for y in [0.5, ht / 2.0, ht - 0.5] {
                cr.move_to(0.0, y.round() + 0.5);
                cr.line_to(w, y.round() + 0.5);
            }
            let _ = cr.stroke();

            let end = now_secs();
            let mut points = h.borrow().clone();
            points.push((end, *n.borrow()));
            let start = end - i64::from(HISTORY_SECS);
            let pad = 2.0; // room for the line's width at 0 and 100 %
            let to_xy = |&(t, v): &Point| ((t - start) as f64 / f64::from(HISTORY_SECS) * w, pad + (1.0 - v.clamp(0.0, 100.0) / 100.0) * (ht - 2.0 * pad));
            // Keep the last point before the window too: the line starts at the left edge.
            let first = points.iter().rposition(|p| p.0 <= start).unwrap_or(0);
            let xy: Vec<(f64, f64)> = points[first..].iter().map(to_xy).map(|(x, y)| (x.max(0.0), y)).collect();
            if xy.len() < 2 {
                return;
            }

            let c = adw::StyleManager::default().accent_color_rgba();
            let (r, g, b) = (c.red().into(), c.green().into(), c.blue().into());
            cr.move_to(xy[0].0, ht);
            xy.iter().for_each(|&(x, y)| cr.line_to(x, y));
            cr.line_to(xy[xy.len() - 1].0, ht);
            cr.close_path();
            cr.set_source_rgba(r, g, b, 0.2);
            let _ = cr.fill();

            cr.move_to(xy[0].0, xy[0].1);
            xy.iter().skip(1).for_each(|&(x, y)| cr.line_to(x, y));
            cr.set_source_rgba(r, g, b, 1.0);
            cr.set_line_width(2.0);
            cr.set_line_join(gtk::cairo::LineJoin::Round);
            let _ = cr.stroke();
        });

        let axis = gtk::Box::builder().build();
        let caption = |text: &str, x: f32| gtk::Label::builder().label(text).css_classes(["caption", "dim-label"]).xalign(x).hexpand(true).build();
        axis.append(&caption(&format!("{} h ago", HISTORY_SECS / 3600), 0.0));
        axis.append(&caption("Now", 1.0));

        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).css_classes(["card", "battery-graph"]).build();
        root.append(&area);
        root.append(&axis);
        root.set_visible(false);
        Self { root, area, history, now }
    }

    fn set_history(&self, points: &[Point]) {
        self.history.replace(points.to_vec());
        // No history: UPower keeps none, or the battery is new.
        self.root.set_visible(!points.is_empty());
        self.area.queue_draw();
    }

    fn set_now(&self, percent: f64) {
        self.now.replace(percent);
        self.area.queue_draw();
    }
}

fn now_secs() -> i64 {
    gtk::glib::real_time() / 1_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_short() {
        assert_eq!(duration(45 * 60), "45 min");
        assert_eq!(duration(2 * 3600), "2 h");
        assert_eq!(duration(3600 + 20 * 60 + 10), "1 h 20 min");
    }

    #[test]
    fn status_says_what_the_battery_does() {
        let b = BatteryState { present: true, percent: 72.0, time_to_empty: 3 * 3600 + 600, ..Default::default() };
        assert_eq!(status_text(&b), "3 h 10 min left");
        let b = BatteryState { charging: true, time_to_full: 1800, ..b };
        assert_eq!(status_text(&b), "Charging, full in 30 min");
        let b = BatteryState { full: true, percent: 100.0, ..b };
        assert_eq!(status_text(&b), "Fully Charged");
    }
}
