//! Hotspot sub-page: a switch, and the network name and password to share, like GNOME.

use super::Network;
use adw::prelude::*;
use nirikara_core::widgets;
use std::rc::Rc;

/// A row with a value the user can copy.
fn copy_row(title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .css_classes(["property"])
        .subtitle_selectable(true)
        .use_markup(false)
        .build();
    let copy = gtk::Button::builder()
        .icon_name("edit-copy-symbolic")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    widgets::name(&copy, &format!("Copy {title}"));
    let r = row.clone();
    copy.connect_clicked(move |b| b.clipboard().set_text(&r.subtitle().unwrap_or_default()));
    row.add_suffix(&copy);
    row
}

pub fn page(net: &Rc<Network>, back: impl Fn() + 'static) -> gtk::Box {
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let n = net.clone();
    switch.connect_state_set(move |_, on| {
        // Also called when we show the system state: act on real changes only.
        if on != n.state.get().hotspot.is_some() {
            n.set_hotspot(on);
        }
        gtk::glib::Propagation::Proceed
    });
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Hotspot", back, Some(switch.upcast_ref())));

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let name = copy_row("Network Name");
    let password = copy_row("Password");
    list.append(&name);
    list.append(&password);
    page.append(&list);

    let off = gtk::Label::builder()
        .label("Other devices can use this computer’s connection. Wi-Fi disconnects while the hotspot is on.")
        .css_classes(["dim-label"])
        .wrap(true)
        .max_width_chars(40)
        .xalign(0.0)
        .build();
    page.append(&off);

    let error = gtk::Label::builder().css_classes(["error"]).wrap(true).max_width_chars(40).xalign(0.0).build();
    page.append(&error);
    let sw = switch.clone();
    net.hotspot_error.subscribe(move |e| {
        error.set_label(e.as_deref().unwrap_or_default());
        error.set_visible(e.is_some());
        // The switch moved when clicked: put it back.
        if e.is_some() {
            sw.set_active(false);
        }
    });

    net.state.clone().subscribe(move |s| {
        switch.set_active(s.hotspot.is_some());
        list.set_visible(s.hotspot.is_some());
        off.set_visible(s.hotspot.is_none());
        if let Some(h) = &s.hotspot {
            // No markup on these rows, so the copy button copies the real text.
            name.set_subtitle(&h.ssid);
            password.set_subtitle(&h.password);
            password.set_visible(!h.password.is_empty());
        }
    });
    page
}
