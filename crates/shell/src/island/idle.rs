//! Collapsed island: the clock, and a dot when notifications wait.

use super::{Island, Page};
use crate::shell::Shell;
use gtk::glib;
use gtk::prelude::*;
use std::rc::{Rc, Weak};

pub fn build(shell: &Rc<Shell>, island: Weak<Island>) -> gtk::Widget {
    let clock = gtk::Label::builder().css_classes(["clock"]).build();
    let dot = gtk::Box::builder().css_classes(["notif-dot"]).valign(gtk::Align::Center).build();
    let root = gtk::Box::builder().spacing(8).css_classes(["island-page"]).build();
    root.append(&clock);
    root.append(&dot);

    let config = shell.config.clone();
    let tick = move || {
        if let Ok(now) = glib::DateTime::now_local() {
            let text = now.format(&config.get().clock.format).unwrap_or_default();
            clock.set_label(text.trim());
        }
    };
    tick();
    glib::timeout_add_seconds_local(1, move || {
        tick();
        glib::ControlFlow::Continue
    });

    shell.services.notifications.list.subscribe(move |list| dot.set_visible(!list.is_empty()));

    let click = gtk::GestureClick::new();
    click.connect_released(move |_, _, _, _| {
        if let Some(island) = island.upgrade() {
            island.toggle(Page::Calendar);
        }
    });
    root.add_controller(click);
    root.upcast()
}
