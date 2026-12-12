//! VPN sub-page: one switch per saved VPN or WireGuard connection.

use crate::shell::Shell;
use crate::widgets;
use adw::prelude::*;
use std::rc::Rc;

pub fn page(shell: &Rc<Shell>, back: impl Fn() + 'static) -> gtk::Box {
    let net = shell.services.network.clone();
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
