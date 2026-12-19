//! Gallery: a few events around today.

use super::{Event, Events};
use adw::prelude::*;
use gtk::glib::DateTime;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, section};
use std::rc::Rc;

pub fn add(events: &Rc<Events>, reg: &mut Registry) {
    let row = section("Calendar Events");
    let (r, ev) = (row.clone(), events.clone());
    let apply: Apply = Rc::new(move || {
        ev.fake.replace(if r.enables_expansion() { samples() } else { Vec::new() });
        ev.changed.update(ev.changed.get() + 1);
    });
    on_enable(&row, &apply);
    apply();
    reg.gallery_row("shell", "Notifications", &row);
}

fn samples() -> Vec<Event> {
    let now = DateTime::now_local().unwrap();
    let today = DateTime::from_local(now.year(), now.month(), now.day_of_month(), 0, 0, 0.0).unwrap();
    let at = |days: i32, h: i32, m: i32, mins: i32, title: &str| {
        let start = today.add_days(days).unwrap().add_hours(h).unwrap().add_minutes(m).unwrap();
        Event { title: title.into(), end: start.add_minutes(mins).unwrap(), start, all_day: mins == 0 }
    };
    let mut all_day = at(1, 0, 0, 0, "Release day");
    all_day.end = all_day.start.add_days(1).unwrap();
    vec![
        at(0, 9, 30, 15, "Stand-up"),
        at(0, 14, 0, 60, "Design review with the whole team about the new dock"),
        all_day,
        at(3, 12, 0, 90, "Lunch"),
    ]
}
