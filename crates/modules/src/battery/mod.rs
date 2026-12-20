//! Battery, through UPower: an icon and a percentage in the island,
//! and the same in the quick settings header. The header opens a page with
//! more details. A notification warns when the battery is low.
//! The page also lists wireless devices, with a notification when one is low.

mod gallery;
mod page;
mod service;
mod warning;

pub use service::*;

use adw::prelude::*;
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

const PAGE: &str = "battery";

pub const MODULE: Module = Module { id: "battery", title: "Battery", icon: "battery-full-symbolic", description: "The battery icon and level in the island, and a page with its history and power use.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("battery/style.css"));
    let battery = Battery::new();
    let profiles = crate::power_profiles::PowerProfiles::new();
    if nirikara_core::is_fake() {
        gallery::add(&battery, &profiles, reg);
    }
    warning::watch(&battery, profiles);

    // One notification when a wireless device gets low, through the notifications module.
    let notified = std::cell::RefCell::new(Vec::new());
    battery.peripherals.subscribe(move |list| {
        for d in newly_low(list, &mut notified.borrow_mut()) {
            let Some(notes) = crate::notifications::current() else { continue };
            let body = format!("{:.0} % left", d.percent);
            notes.post(false, "Battery", &d.icon, &format!("{} Battery Low", d.name), &body, &[], |_| {});
        }
    });

    let b = battery.clone();
    reg.status_icon(move |_| {
        let icon = gtk::Image::new();
        let label = gtk::Label::new(None);
        let row = gtk::Box::builder().spacing(8).build();
        row.append(&icon);
        row.append(&label);
        b.state.subscribe(move |b| {
            icon.set_visible(b.present);
            icon.set_icon_name(Some(&b.icon));
            label.set_visible(b.present);
            label.set_label(&format!("{:.0}%", b.percent));
        });
        row.upcast()
    });

    let b = battery.clone();
    reg.quick_header(move |ctx| {
        let icon = gtk::Image::new();
        let label = gtk::Label::builder().xalign(0.0).css_classes(["heading"]).build();
        let row = gtk::Box::builder().spacing(8).build();
        row.append(&icon);
        row.append(&label);
        let button = gtk::Button::builder().child(&row).css_classes(["flat"]).tooltip_text("Battery Details").build();
        let open = ctx.quick_page_opener(PAGE);
        button.connect_clicked(move |_| open());
        // A desktop has no battery, but may have wireless devices: then the button opens their list.
        let (btn, battery) = (button.clone(), b.clone());
        let refresh = Rc::new(move || {
            let (b, devices) = (battery.state.get(), battery.peripherals.get());
            if b.present {
                label.set_label(&format!("{:.0} %", b.percent));
                nirikara_core::widgets::name(&btn, &format!("Battery Details, {:.0} %", b.percent));
                icon.set_icon_name(Some(&b.icon));
            } else if let Some(d) = devices.first() {
                label.set_label("Devices");
                nirikara_core::widgets::name(&btn, "Battery of Devices");
                icon.set_icon_name(Some(&d.icon));
            }
            btn.set_visible(b.present || !devices.is_empty());
        });
        let r = refresh.clone();
        b.state.subscribe(move |_| r());
        b.peripherals.subscribe(move |_| refresh());
        button.upcast()
    });

    let b = battery.clone();
    reg.find(
        "Battery",
        "power energy charge",
        "battery-full-symbolic",
        move || {
            let s = b.state.get();
            match s.present {
                true => Some(format!("{:.0} %", s.percent)),
                false => (!b.peripherals.get().is_empty()).then(|| "Battery of devices".to_string()),
            }
        },
        |ctx| ctx.quick_page_opener(PAGE)(),
    );
    reg.quick_page(PAGE, move |ctx| crate::with_settings_link(page::page(&battery, ctx.quick_page_opener("main")), ctx, "Power Settings", "power"));
}

pub(crate) fn icon_name(percent: f64, charging: bool) -> String {
    let level = (percent / 10.0).round() as u32 * 10;
    format!("battery-level-{level}{}-symbolic", if charging { "-charging" } else { "" })
}

/// A battery icon and the level, like the laptop's battery in quick settings.
pub(crate) fn level_badge(percent: f64) -> gtk::Box {
    let text = format!("{percent:.0} %");
    let b = gtk::Box::builder().spacing(4).valign(gtk::Align::Center).css_classes(["dim-label"]).build();
    b.append(&gtk::Image::from_icon_name(&icon_name(percent, false)));
    b.append(&gtk::Label::builder().label(&text).css_classes(["numeric"]).build());
    b.set_tooltip_text(Some(&format!("Battery {text}")));
    b
}
