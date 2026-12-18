//! Calendar and notification list, opened by a click on the clock.

use super::{Notification, Notifications, card};
use adw::prelude::*;
use nirikara_core::{Observable, Shell, widgets};
use std::cell::RefCell;
use std::rc::Rc;

/// Builds a widget for under the month grid, from the grid itself.
pub type UnderCalendar = Rc<dyn Fn(&gtk::Calendar) -> gtk::Widget>;

thread_local! {
    /// Set by another module (events). A change rebuilds it in open pages.
    pub static UNDER_CALENDAR: Rc<Observable<Option<UnderCalendar>>> = Observable::new(None);
    /// Plugins' widgets, below the events, by module id. A change rebuilds them in open pages.
    pub static CALENDAR_ITEMS: Rc<Observable<Vec<(&'static str, CalendarItem)>>> = Observable::new(Vec::new());
}

/// Builds a plugin's widget for under the calendar.
pub type CalendarItem = Rc<dyn Fn() -> gtk::Widget>;

pub fn build(shell: &Rc<Shell>, svc: &Rc<Notifications>) -> gtk::Widget {
    let svc = svc.clone();

    let title = gtk::Label::builder().label("Notifications").css_classes(["title-4"]).hexpand(true).xalign(0.0).build();
    let clear = gtk::Button::builder().label("Clear").css_classes(["flat"]).build();
    let s = svc.clone();
    clear.connect_clicked(move |_| s.clear());
    let top = gtk::Box::builder().spacing(8).build();
    top.append(&title);
    top.append(&clear);

    let cards = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(420)
        .vexpand(true)
        .child(&cards)
        .build();
    let empty = adw::StatusPage::builder()
        .icon_name("preferences-system-notifications-symbolic")
        .title("No Notifications")
        .css_classes(["compact"])
        .vexpand(true)
        .build();

    let dnd = gtk::Switch::builder().valign(gtk::Align::Center).build();
    widgets::name(&dnd, "Do Not Disturb");
    let s = shell.clone();
    dnd.connect_state_set(move |_, on| {
        if on != s.config.get().notifications.do_not_disturb {
            s.edit_config(|c| c.notifications.do_not_disturb = on);
        }
        gtk::glib::Propagation::Proceed
    });
    shell.config.subscribe({
        let dnd = dnd.clone();
        move |c| dnd.set_active(c.notifications.do_not_disturb)
    });
    let dnd_row = gtk::Box::builder().spacing(8).build();
    dnd_row.append(&gtk::Label::builder().label("Do Not Disturb").hexpand(true).xalign(0.0).build());
    dnd_row.append(&dnd);

    let left = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).width_request(360).build();
    left.append(&top);
    left.append(&scroll);
    left.append(&empty);
    left.append(&dnd_row);

    let s = svc.clone();
    // The cards shown, kept while their notification does not change: a reply
    // being typed survives other notifications coming and going.
    let shown: RefCell<Vec<(Notification, gtk::Widget)>> = RefCell::default();
    svc.list.subscribe(move |list| {
        let mut old = shown.take();
        let new: Vec<_> = list
            .iter()
            .map(|n| match old.iter().position(|(o, _)| o == n) {
                Some(i) => old.swap_remove(i),
                None => (n.clone(), card::card(n, &s)),
            })
            .collect();
        for (_, w) in old {
            cards.remove(&w);
        }
        let mut prev: Option<gtk::Widget> = None;
        for (_, w) in &new {
            match w.parent() {
                Some(_) => cards.reorder_child_after(w, prev.as_ref()),
                None => cards.insert_child_after(w, prev.as_ref()),
            }
            prev = Some(w.clone());
        }
        shown.replace(new);
        scroll.set_visible(!list.is_empty());
        empty.set_visible(list.is_empty());
        clear.set_sensitive(!list.is_empty());
    });

    // GNOME-style header: the weekday, then the full date. A click goes back to today.
    let weekday = gtk::Label::builder().xalign(0.0).css_classes(["day-label"]).build();
    let date = gtk::Label::builder().xalign(0.0).css_classes(["date-label"]).build();
    let header = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    header.append(&weekday);
    header.append(&date);
    let today = gtk::Button::builder().child(&header).css_classes(["flat", "today-button"]).build();
    let calendar = gtk::Calendar::new();
    let right =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Start).build();
    let items = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).visible(false).build();
    right.append(&today);
    right.append(&calendar);
    right.append(&items);
    let under: RefCell<Option<gtk::Widget>> = RefCell::default();
    let (r, c) = (right.clone(), calendar.clone());
    UNDER_CALENDAR.with(|u| u.clone()).subscribe(move |make| {
        if let Some(w) = under.take() {
            r.remove(&w);
        }
        if let Some(make) = make {
            let w = make(&c);
            r.insert_child_after(&w, Some(&c));
            under.replace(Some(w));
        }
    });
    CALENDAR_ITEMS.with(|i| i.clone()).subscribe(move |list| {
        widgets::clear(&items);
        for (_, make) in list {
            items.append(&make());
        }
        items.set_visible(!list.is_empty());
    });

    let root = gtk::Box::builder().spacing(16).css_classes(["island-page", "panel"]).build();
    root.append(&left);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&right);
    let reset = move || {
        let Ok(now) = gtk::glib::DateTime::now_local() else { return };
        weekday.set_label(&now.format("%A").map(|s| s.to_string()).unwrap_or_default());
        date.set_label(&now.format("%e %B %Y").map(|s| s.trim().to_string()).unwrap_or_default());
        calendar.set_date(&now);
    };
    let r = reset.clone();
    today.connect_clicked(move |_| r());
    // Back to today each time the page opens.
    root.connect_map(move |_| reset());
    root.upcast()
}
