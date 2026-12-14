//! Wi-Fi sub-page: networks in range. NetworkManager asks the agent for passwords.

use super::icons;
use super::{AccessPoint, Network};
use adw::prelude::*;
use nirikara_core::widgets;
use std::rc::Rc;

pub fn page(net: &Rc<Network>, back: impl Fn() + 'static) -> gtk::Box {
    let net = net.clone();
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let n = net.clone();
    switch.connect_state_set(move |_, on| {
        // Also called when we show the system state: act on real changes only.
        if on != n.state.get().wifi_enabled {
            n.set_wifi_enabled(on);
        }
        gtk::glib::Propagation::Proceed
    });
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Wi-Fi", back, Some(switch.upcast_ref())));

    let (scroll, list) = widgets::scrolled_list(320);
    list.add_css_class("boxed-list");
    page.append(&scroll);

    let error = gtk::Label::builder().css_classes(["error"]).wrap(true).xalign(0.0).visible(false).build();
    page.append(&error);

    let connect = {
        let (net, error) = (net.clone(), error.clone());
        move |ap: &AccessPoint| {
            error.set_visible(false);
            let error = error.clone();
            net.connect_wifi(ap, move |res| {
                if let Err(e) = res {
                    error.set_label(&e);
                    error.set_visible(true);
                }
            });
        }
    };

    net.state.clone().subscribe(move |s| {
        switch.set_active(s.wifi_enabled);
        list.remove_all();
        for ap in &s.access_points {
            let row =
                adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&ap.ssid)).activatable(true).build();
            row.add_prefix(&gtk::Image::from_icon_name(icons::wifi_signal(ap.signal)));
            if ap.active {
                row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
            } else if ap.secure && !ap.known {
                row.add_suffix(&gtk::Image::from_icon_name("system-lock-screen-symbolic"));
            }
            let (ap, net, connect) = (ap.clone(), net.clone(), connect.clone());
            row.connect_activated(move |_| {
                if ap.active {
                    net.set_connection(&ap.ssid, false);
                } else {
                    connect(&ap);
                }
            });
            list.append(&row);
        }
        list.set_visible(s.wifi_enabled && !s.access_points.is_empty());
    });
    page
}
