//! Collapsed island: the clock (and the modules' badges, like the
//! notification dot), then the status zones (plugins' icons, each its own
//! click), then the modules' status icons, battery last. A click on the
//! clock opens the calendar, a click on the icons opens quick settings.

use super::{QUICK_SETTINGS, zone};
use crate::module::Ctx;
use gtk::glib;
use gtk::prelude::*;

pub fn build(ctx: &Ctx) -> gtk::Widget {
    let reg = ctx.shell.registry();
    let clock = gtk::Label::builder().css_classes(["clock"]).build();
    let time = gtk::Box::builder().spacing(8).build();
    time.append(&clock);
    reg.clock_badges.iter().for_each(|make| time.append(&make(ctx)));
    let icons = gtk::Box::builder().spacing(8).build();
    reg.status_icons.iter().for_each(|make| icons.append(&make(ctx)));
    let root = gtk::Box::builder().spacing(4).css_classes(["island-page", "idle"]).build();
    reg.island_items.iter().for_each(|make| root.append(&make(ctx)));
    root.append(&time);
    for (page, make) in &reg.status_zones {
        let w = make(ctx);
        match page {
            Some(page) => zone(&w, ctx.island.clone(), page),
            None => {
                w.add_css_class("island-zone");
                w.set_cursor_from_name(Some("pointer"));
            }
        }
        root.append(&w);
    }
    root.append(&icons);

    let config = ctx.shell.config.clone();
    let tick = move || {
        if let Ok(now) = glib::DateTime::now_local() {
            let text = now.format(&config.get().clock.format).unwrap_or_default();
            clock.set_label(text.trim());
        }
    };
    tick();
    // Scoped: the timer ends when the island's content is rebuilt.
    crate::spawn(async move {
        loop {
            glib::timeout_future_seconds(1).await;
            tick();
        }
    });

    zone(&time, ctx.island.clone(), "calendar");
    zone(&icons, ctx.island.clone(), QUICK_SETTINGS);
    root.upcast()
}
