//! Calendar and notification list, opened by a click on the clock.

use crate::shell::Shell;
use crate::widgets::{self, notification};
use adw::prelude::*;
use std::rc::Rc;

pub fn build(shell: &Rc<Shell>) -> gtk::Widget {
    let svc = shell.services.notifications.clone();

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
    svc.list.subscribe(move |list| {
        widgets::clear(&cards);
        for n in list {
            cards.append(&notification::card(n, &s));
        }
        scroll.set_visible(!list.is_empty());
        empty.set_visible(list.is_empty());
        clear.set_sensitive(!list.is_empty());
    });

    let calendar = gtk::Calendar::builder().valign(gtk::Align::Start).build();
    let root = gtk::Box::builder().spacing(16).css_classes(["island-page", "panel"]).build();
    root.append(&left);
    root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    root.append(&calendar);
    // Back to today each time the page opens.
    root.connect_map(move |_| {
        if let Ok(now) = gtk::glib::DateTime::now_local() {
            calendar.set_date(&now);
        }
    });
    root.upcast()
}
