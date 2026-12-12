//! power-profiles-daemon: power-saver, balanced, performance.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::{Observable, dbus};
use std::cell::RefCell;
use std::rc::Rc;

pub const PROFILES: [&str; 3] = ["power-saver", "balanced", "performance"];

pub struct PowerProfiles {
    /// `None` when the daemon is not running.
    pub active: Rc<Observable<Option<String>>>,
    proxy: RefCell<Option<gio::DBusProxy>>,
}

impl PowerProfiles {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { active: Observable::new(None), proxy: RefCell::new(None) });
        let weak = Rc::downgrade(&this);
        glib::spawn_future_local(async move {
            let proxy = match dbus::proxy(
                gio::BusType::System,
                "net.hadess.PowerProfiles",
                "/net/hadess/PowerProfiles",
                "net.hadess.PowerProfiles",
            )
            .await
            {
                Ok(p) => p,
                Err(e) => return eprintln!("power-profiles: {e}"),
            };
            let Some(this) = weak.upgrade() else { return };
            let active = this.active.clone();
            let read = move |p: &gio::DBusProxy| active.update(dbus::prop(p, "ActiveProfile"));
            read(&proxy);
            dbus::on_props_changed(&proxy, read);
            this.proxy.replace(Some(proxy));
        });
        this
    }

    pub fn set(&self, profile: &str) {
        if niri_shell_core::is_fake() {
            return self.active.update(Some(profile.to_string()));
        }
        let Some(proxy) = self.proxy.borrow().clone() else { return };
        let value = profile.to_variant();
        glib::spawn_future_local(async move {
            if let Err(e) = dbus::set_prop(&proxy, "ActiveProfile", value).await {
                eprintln!("power-profiles: {e}");
            }
        });
    }
}
