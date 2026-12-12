//! VPN sub-page: one switch per saved VPN or WireGuard connection.

use super::Network;
use adw::prelude::*;
use niri_shell_core::widgets;
use std::rc::Rc;

pub fn page(net: &Rc<Network>, back: impl Fn() + 'static) -> gtk::Box {
    let net = net.clone();
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("VPN", back, None));
    let (scroll, list) = widgets::scrolled_list(320);
    list.add_css_class("boxed-list");
    page.append(&scroll);

    net.state.clone().subscribe(move |s| {
        list.remove_all();
        for v in &s.vpns {
            let switch = gtk::Switch::builder().active(v.active).valign(gtk::Align::Center).build();
            let row = adw::ActionRow::builder()
                .title(gtk::glib::markup_escape_text(&v.name))
                .activatable_widget(&switch)
                .build();
            row.add_suffix(&switch);
            let (net, name) = (net.clone(), v.name.clone());
            switch.connect_state_set(move |_, on| {
                net.set_connection(&name, on);
                gtk::glib::Propagation::Proceed
            });
            list.append(&row);
        }
    });
    page
}
