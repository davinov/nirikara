//! Calendar events: the selected day's events under the month grid of the
//! calendar page, and a mark on each day that has some.

mod ics;
mod service;

pub use ics::Event;
pub use service::*;

use crate::notifications::{UNDER_CALENDAR, UnderCalendar};
use adw::prelude::*;
use gtk::glib::DateTime;
use nirikara_core::knobs::{Apply, on_enable, section};
use nirikara_core::{Module, Registry, Shell, widgets};
use std::cell::RefCell;
use std::rc::Rc;

pub const MODULE: Module = Module {
    id: "events",
    title: "Calendar Events",
    icon: "x-office-calendar-symbolic",
    description: "Shows the events of your calendars under the calendar of Notifications. Needs the Notifications module and evolution-data-server.",
    start,
    prefs: |_| {},
};

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let events = Events::new();
    if nirikara_core::is_fake() {
        gallery(&events, reg);
    }
    let under: UnderCalendar = Rc::new(move |cal| list(&events, cal));
    UNDER_CALENDAR.with(|u| u.set(Some(under)));
    nirikara_core::on_drop(|| UNDER_CALENDAR.with(|u| u.set(None)));
}

/// The list for the selected day. It loads the shown month and marks its days.
fn list(events: &Rc<Events>, cal: &gtk::Calendar) -> gtk::Widget {
    let rows =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(6).visible(false).build();
    let month: Rc<RefCell<Vec<Event>>> = Rc::default();

    let (r, m) = (rows.clone(), month.clone());
    let show_day = Rc::new(move |cal: &gtk::Calendar| {
        widgets::clear(&r);
        let d = cal.date();
        let Ok(from) = DateTime::from_local(d.year(), d.month(), d.day_of_month(), 0, 0, 0.0) else { return };
        let to = from.add_days(1).unwrap();
        let mut any = false;
        for e in m.borrow().iter().filter(|e| e.start < to && (e.end > from || e.start >= from)) {
            let time = if e.all_day { "All day".into() } else { e.start.format("%H:%M").unwrap_or_default() };
            let row = gtk::Box::builder().spacing(10).build();
            row.append(
                &gtk::Label::builder()
                    .label(time)
                    .width_chars(7)
                    .xalign(0.0)
                    .css_classes(["dim-label", "numeric"])
                    .build(),
            );
            row.append(
                &gtk::Label::builder()
                    .label(&e.title)
                    .hexpand(true)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .build(),
            );
            r.append(&row);
            any = true;
        }
        r.set_visible(any);
    });

    let (ev, s) = (events.clone(), show_day.clone());
    let load = Rc::new(move |cal: &gtk::Calendar| {
        let (year, mon) = (cal.year(), cal.month() + 1);
        let Ok(from) = DateTime::from_local(year, mon, 1, 0, 0, 0.0) else { return };
        let to = from.add_months(1).unwrap();
        let (ev, s, m, cal) = (ev.clone(), s.clone(), month.clone(), cal.clone());
        nirikara_core::spawn(async move {
            let list = ev.fetch(&from, &to).await;
            // The user moved to another month while it loaded.
            if (cal.year(), cal.month() + 1) != (year, mon) {
                return;
            }
            cal.clear_marks();
            for e in &list {
                let mut day = e.start.clone().max(from.clone());
                day = DateTime::from_local(day.year(), day.month(), day.day_of_month(), 0, 0, 0.0).unwrap();
                while day < to {
                    cal.mark_day(day.day_of_month() as u32);
                    day = day.add_days(1).unwrap();
                    if day >= e.end {
                        break;
                    }
                }
            }
            m.replace(list);
            s(&cal);
        });
    });

    cal.connect_day_selected(move |c| show_day(c));
    for prop in ["month", "year"] {
        let l = load.clone();
        cal.connect_notify_local(Some(prop), move |c, _| l(c));
    }
    let c = cal.clone();
    events.changed.subscribe(move |_| load(&c));
    rows.upcast()
}

/// Gallery: a few events around today.
fn gallery(events: &Rc<Events>, reg: &mut Registry) {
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
