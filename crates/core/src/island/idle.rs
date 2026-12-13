//! Collapsed island: the clock (and the modules' badges, like the
//! notification dot), then the modules' status icons. A click on the
//! clock opens the calendar, a click on the icons opens quick settings.

use super::QUICK_SETTINGS;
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
    let root = gtk::Box::builder().spacing(16).css_classes(["island-page"]).build();
    reg.island_items.iter().for_each(|make| root.append(&make(ctx)));
    root.append(&time);
    root.append(&icons);

    let config = ctx.shell.config.clone();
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

    on_click(&time, ctx, "calendar");
    on_click(&icons, ctx, QUICK_SETTINGS);
    root.upcast()
}

fn on_click(widget: &gtk::Box, ctx: &Ctx, page: &'static str) {
    let click = gtk::GestureClick::new();
    let island = ctx.island.clone();
    click.connect_released(move |_, _, _, _| {
        if let Some(island) = island.upgrade() {
            island.toggle(page);
        }
    });
    widget.add_controller(click);
}
