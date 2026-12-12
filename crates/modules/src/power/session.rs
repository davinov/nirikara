//! Power actions through logind. Lock and log out are in the shell,
//! because they depend on the config and on niri.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

fn logind(method: &'static str) {
    if niri_shell_core::is_fake() {
        return eprintln!("fake mode: {method} skipped");
    }
    glib::spawn_future_local(async move {
        let res = async {
            let bus = gio::bus_get_future(gio::BusType::System).await?;
            bus.call_future(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                method,
                Some(&(true,).to_variant()), // interactive: let polkit ask if needed
                None,
                gio::DBusCallFlags::NONE,
                -1,
            )
            .await
        }
        .await;
        if let Err(e) = res {
            eprintln!("{method}: {e}");
        }
    });
}

pub fn power_off() {
    logind("PowerOff");
}

pub fn reboot() {
    logind("Reboot");
}

pub fn suspend() {
    logind("Suspend");
}
