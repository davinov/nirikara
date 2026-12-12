//! Status icons (network, Bluetooth, volume, battery). A click opens
//! quick settings in the island of the same monitor.

use crate::icons;
use crate::island::{Island, Page};
use crate::shell::Shell;
use gtk::prelude::*;
use std::rc::{Rc, Weak};

pub fn build(shell: &Rc<Shell>, island: Weak<Island>) -> gtk::Button {
    let svc = &shell.services;
    let net = gtk::Image::new();
    let bt = gtk::Image::from_icon_name("bluetooth-active-symbolic");
    let vol = gtk::Image::new();
    let bat = gtk::Image::new();
    let bat_label = gtk::Label::new(None);
    let row = gtk::Box::builder().spacing(8).build();
    for w in
        [net.upcast_ref::<gtk::Widget>(), bt.upcast_ref(), vol.upcast_ref(), bat.upcast_ref(), bat_label.upcast_ref()]
    {
        row.append(w);
    }

    svc.network.state.subscribe(move |s| net.set_icon_name(Some(icons::network(s))));
    svc.bluetooth.state.subscribe(move |s| bt.set_visible(s.devices.iter().any(|d| d.connected)));
    svc.audio.state.subscribe(move |a| vol.set_icon_name(Some(icons::volume(*a))));
    svc.battery.state.subscribe(move |b| {
        bat.set_visible(b.present);
        bat.set_icon_name(Some(&b.icon));
        bat_label.set_visible(b.present);
        bat_label.set_label(&format!("{:.0}%", b.percent));
    });

    let button = gtk::Button::builder().child(&row).css_classes(["flat"]).build();
    button.connect_clicked(move |_| {
        if let Some(i) = island.upgrade() {
            i.toggle(Page::QuickSettings);
        }
    });
    button
}
