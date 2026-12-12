//! Wi-Fi sub-page: networks in range, password prompt for new ones.

use crate::icons;
use crate::shell::Shell;
use crate::widgets;
use adw::prelude::*;
use niri_shell_services::network::AccessPoint;
use std::cell::RefCell;
use std::rc::Rc;

pub fn page(shell: &Rc<Shell>, back: impl Fn() + 'static) -> gtk::Box {
    let net = shell.services.network.clone();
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

    // Password prompt for a secured network we do not know yet.
    let target: Rc<RefCell<Option<AccessPoint>>> = Rc::default();
    let password = adw::PasswordEntryRow::builder().title("Password").show_apply_button(true).visible(false).build();
    let error = gtk::Label::builder().css_classes(["error"]).wrap(true).xalign(0.0).visible(false).build();
    let prompt = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    prompt.append(&password);
    prompt.set_visible(false);
    page.append(&prompt);
    page.append(&error);

    let connect = {
        let (net, error) = (net.clone(), error.clone());
        move |ap: &AccessPoint, pw: Option<String>| {
            error.set_visible(false);
            let error = error.clone();
            net.connect_wifi(ap, pw, move |res| {
                if let Err(e) = res {
                    error.set_label(&e);
                    error.set_visible(true);
                }
            });
        }
    };

    {
        let (target, prompt, connect) = (target.clone(), prompt.clone(), connect.clone());
        password.connect_apply(move |row| {
            if let Some(ap) = target.borrow().as_ref() {
                connect(ap, Some(row.text().to_string()));
            }
            row.set_text("");
            prompt.set_visible(false);
        });
    }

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
            let (ap, net, target, prompt, password, connect) =
                (ap.clone(), net.clone(), target.clone(), prompt.clone(), password.clone(), connect.clone());
            row.connect_activated(move |_| {
                if ap.active {
                    net.set_connection(&ap.ssid, false);
                } else if ap.secure && !ap.known {
                    password.set_title(&format!("Password for {}", ap.ssid));
                    target.replace(Some(ap.clone()));
                    prompt.set_visible(true);
                    password.set_visible(true);
                    password.grab_focus();
                } else {
                    connect(&ap, None);
                }
            });
            list.append(&row);
        }
        list.set_visible(s.wifi_enabled && !s.access_points.is_empty());
    });
    page
}
