//! The prompt: an island page with the device, to allow it once or always.

use super::Thunderbolt;
use gtk::prelude::*;
use std::rc::Rc;

pub fn build(tb: &Rc<Thunderbolt>) -> nirikara_core::module::Page {
    let icon = gtk::Image::builder()
        .icon_name("thunderbolt-symbolic")
        .valign(gtk::Align::Start)
        .css_classes(["icon"])
        .build();
    let title = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(36).css_classes(["title-4"]).build();
    let vendor = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
    let message = gtk::Label::builder()
        .label("This device wants to connect. Allow it only if you trust it.")
        .xalign(0.0)
        .wrap(true)
        .max_width_chars(40)
        .build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
    [&title, &vendor, &message].into_iter().for_each(|w| text.append(w));
    let head = gtk::Box::builder().spacing(14).build();
    head.append(&icon);
    head.append(&text);

    let error = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["error"]).build();
    let spinner = gtk::Spinner::new();
    let once = gtk::Button::with_label("Allow Once");
    let always = gtk::Button::builder().label("Always Allow").css_classes(["suggested-action"]).build();
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    buttons.append(&once);
    buttons.append(&always);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .width_request(380)
        .css_classes(["island-page", "panel", "thunderbolt"])
        .build();
    [head.upcast_ref::<gtk::Widget>(), spinner.upcast_ref(), error.upcast_ref(), buttons.upcast_ref()]
        .into_iter()
        .for_each(|w| root.append(w));

    let t = tb.clone();
    once.connect_clicked(move |_| t.allow(false));
    let t = tb.clone();
    always.connect_clicked(move |_| t.allow(true));

    tb.prompt.subscribe(move |p| {
        let Some(p) = p else { return };
        title.set_label(&p.device.name);
        vendor.set_label(&p.device.vendor);
        vendor.set_visible(!p.device.vendor.is_empty());
        error.set_label(&p.error);
        error.set_visible(!p.error.is_empty());
        spinner.set_visible(p.busy);
        spinner.set_spinning(p.busy);
        buttons.set_sensitive(!p.busy);
    });

    let t = tb.clone();
    nirikara_core::module::Page {
        widget: root.upcast(),
        on_show: None,
        // Escape, or a click outside: no answer. Asked again when plugged in again.
        on_hide: Some(Box::new(move || t.dismiss())),
    }
}
