//! Bluetooth sub-page: paired devices, click to connect or disconnect.

use crate::shell::Shell;
use crate::widgets;
use adw::prelude::*;
use std::rc::Rc;

pub fn page(shell: &Rc<Shell>, back: impl Fn() + 'static) -> gtk::Box {
    let bt = shell.services.bluetooth.clone();
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let b = bt.clone();
    switch.connect_state_set(move |_, on| {
        if on != b.state.get().powered {
            b.set_powered(on);
        }
        gtk::glib::Propagation::Proceed
    });
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Bluetooth", back, Some(switch.upcast_ref())));
    let (scroll, list) = widgets::scrolled_list(320);
    list.add_css_class("boxed-list");
    page.append(&scroll);
    let hint = gtk::Label::builder()
        .label("Pair new devices with bluetoothctl or Blueman.")
        .css_classes(["dim-label", "caption"])
        .xalign(0.0)
        .build();
    page.append(&hint);

    bt.state.clone().subscribe(move |s| {
        switch.set_active(s.powered);
        list.remove_all();
        for d in &s.devices {
            let row = adw::ActionRow::builder()
                .title(gtk::glib::markup_escape_text(&d.name))
                .subtitle(if d.connected { "Connected" } else { "" })
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name(&d.icon));
            let (bt, path, connected) = (bt.clone(), d.path.clone(), d.connected);
            row.connect_activated(move |_| bt.set_connected(&path, !connected));
            list.append(&row);
        }
        list.set_visible(s.powered && !s.devices.is_empty());
    });
    page
}
