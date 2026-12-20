//! Captive portal (hotel, train or airport Wi-Fi): a notification that opens
//! the sign-in page. It goes away once the connection is full.

use super::{Network, Primary};
use gtk::gio;
use crate::notifications::Notifications;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// A plain http page. The portal sends any such page to its sign-in page.
const PAGE: &str = "http://nmcheck.gnome.org/";

pub fn watch(net: &Rc<Network>) {
    let was = Cell::new(false);
    // The service that posted the notification, and its ID. A new service
    // (the module turned off and on) starts its IDs again at 1.
    let shown: Rc<RefCell<Option<(Weak<Notifications>, u32)>>> = Rc::default();
    net.state.subscribe(move |s| {
        if was.replace(s.portal) == s.portal {
            return;
        }
        if let Some((notes, id)) = shown.take()
            && let Some(notes) = notes.upgrade()
            && notes.list.get().iter().any(|n| n.id == id)
        {
            notes.close(id, crate::notifications::DISMISSED);
        }
        if !s.portal {
            return;
        }
        // The notification goes through the notifications module: none while it is off.
        let Some(notes) = crate::notifications::current() else { return };
        let body = match &s.primary {
            Primary::Wifi { ssid, .. } if !ssid.is_empty() => {
                // The body is read as markup: the network name must not be.
                let ssid = gtk::glib::markup_escape_text(ssid);
                format!("“{ssid}” needs you to sign in before you can use the internet.")
            }
            _ => "This network needs you to sign in before you can use the internet.".to_string(),
        };
        let icon = match s.primary {
            Primary::Wired => "network-wired-symbolic",
            _ => "network-wireless-symbolic",
        };
        let id = notes.post(false, "Network", icon, "Sign In to Network", &body, &[("sign-in", "Sign In")], |_| open_page());
        shown.replace(Some((Rc::downgrade(&notes), id)));
    });
}

fn open_page() {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: {PAGE} not opened");
    }
    match gio::AppInfo::default_for_uri_scheme("http") {
        Some(app) => nirikara_plugin::launch::files(&app, &[gio::File::for_uri(PAGE)]),
        None => eprintln!("network: no web browser to open {PAGE}"),
    }
}
