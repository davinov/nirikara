//! Thunderbolt and USB4 devices through boltd: the ones that wait for approval.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

const BOLT: &str = "org.freedesktop.bolt";
const MANAGER: &str = "org.freedesktop.bolt1.Manager";
const DEVICE: &str = "org.freedesktop.bolt1.Device";
/// boltd's `BoltAuthCtrl` with no flag.
const NO_FLAGS: &str = "none";

/// A device boltd knows: plugged in now, or stored from before.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: String,
    pub uid: String,
    pub name: String,
    pub vendor: String,
    /// boltd's status: "connected" means plugged in and not authorized yet.
    pub status: String,
    /// boltd keeps it in its database: it decides itself.
    pub stored: bool,
}

impl Device {
    /// Plugged in, with no decision yet: ask the user.
    fn waits(&self) -> bool {
        self.status == "connected" && !self.stored
    }

    /// Plugged in, and not authorized yet (or the last try failed).
    fn pending(&self) -> bool {
        matches!(self.status.as_str(), "connected" | "authorizing" | "auth-error")
    }

    fn plugged(&self) -> bool {
        !matches!(self.status.as_str(), "disconnected" | "unknown")
    }
}

/// The question on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub device: Device,
    /// boltd works on the answer.
    pub busy: bool,
    pub error: String,
}

pub struct Thunderbolt {
    pub devices: Rc<Observable<Vec<Device>>>,
    pub prompt: Rc<Observable<Option<Prompt>>>,
    /// Devices the user closed the prompt for: not asked again until plugged in again.
    dismissed: RefCell<Vec<String>>,
    manager: RefCell<Option<gio::DBusProxy>>,
    proxies: RefCell<HashMap<String, gio::DBusProxy>>,
    pub(super) me: Weak<Thunderbolt>,
}

fn read(p: &gio::DBusProxy) -> Device {
    let name: String = dbus::prop(p, "Label").filter(|s: &String| !s.is_empty()).or_else(|| dbus::prop(p, "Name")).unwrap_or_default();
    Device {
        path: p.object_path().to_string(),
        uid: dbus::prop(p, "Uid").unwrap_or_default(),
        name: if name.is_empty() { "Thunderbolt Device".into() } else { name },
        vendor: dbus::prop(p, "Vendor").unwrap_or_default(),
        status: dbus::prop(p, "Status").unwrap_or_default(),
        stored: dbus::prop(p, "Stored").unwrap_or(false),
    }
}

/// The error text for the user: without the D-Bus error name.
fn message(e: &glib::Error) -> String {
    let mut e = e.clone();
    gio::DBusError::strip_remote_error(&mut e);
    e.message().to_string()
}

impl Thunderbolt {
    /// No boltd yet.
    fn empty() -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            devices: Observable::new(Vec::new()),
            prompt: Observable::new(None),
            dismissed: RefCell::default(),
            manager: RefCell::default(),
            proxies: RefCell::default(),
            me: me.clone(),
        })
    }

    pub fn new() -> Rc<Self> {
        let this = Self::empty();
        if nirikara_core::is_fake() {
            return this;
        }
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            // No autostart: boltd starts with the system when it is installed.
            let manager = match gio::DBusProxy::for_bus_future(
                gio::BusType::System,
                gio::DBusProxyFlags::DO_NOT_AUTO_START,
                None,
                BOLT,
                "/org/freedesktop/bolt",
                MANAGER,
            )
            .await
            {
                Ok(m) => m,
                Err(e) => return eprintln!("thunderbolt: {e}"),
            };
            let Some(this) = weak.upgrade() else { return };
            this.manager.replace(Some(manager.clone()));
            let w = weak.clone();
            dbus::on_signal(&manager, "DeviceAdded", move |_| {
                if let Some(this) = w.upgrade() {
                    this.load();
                }
            });
            let w = weak.clone();
            dbus::on_signal(&manager, "DeviceRemoved", move |_| {
                if let Some(this) = w.upgrade() {
                    this.load();
                }
            });
            // boltd starts or stops.
            let w = weak.clone();
            let id = manager.connect_notify_local(Some("g-name-owner"), move |_, _| {
                if let Some(this) = w.upgrade() {
                    this.load();
                }
            });
            let m = manager.downgrade();
            nirikara_core::on_drop(move || {
                if let Some(m) = m.upgrade() {
                    m.disconnect(id);
                }
            });
            this.load();
        });
        this
    }

    /// Reads the device list again from boltd.
    fn load(&self) {
        let Some(manager) = self.manager.borrow().clone() else { return };
        let weak = self.me.clone();
        nirikara_core::spawn(async move {
            if manager.name_owner().is_none() {
                if let Some(this) = weak.upgrade() {
                    this.proxies.borrow_mut().clear();
                    this.set_devices(Vec::new());
                }
                return;
            }
            let paths = match manager.call_future("ListDevices", None, gio::DBusCallFlags::NONE, -1).await {
                Ok(v) => v.get::<(Vec<glib::variant::ObjectPath>,)>().map(|(p,)| p).unwrap_or_default(),
                Err(e) => return eprintln!("thunderbolt: {e}"),
            };
            let mut proxies = HashMap::new();
            for path in paths {
                let path = path.to_string();
                let old = weak.upgrade().and_then(|t| t.proxies.borrow().get(&path).cloned());
                let proxy = match old {
                    Some(p) => p,
                    None => match dbus::proxy(gio::BusType::System, BOLT, &path, DEVICE).await {
                        Ok(p) => {
                            let w = weak.clone();
                            dbus::on_props_changed(&p, move |_| {
                                if let Some(this) = w.upgrade() {
                                    this.refresh();
                                }
                            });
                            p
                        }
                        Err(e) => {
                            eprintln!("thunderbolt: {path}: {e}");
                            continue;
                        }
                    },
                };
                proxies.insert(path, proxy);
            }
            let Some(this) = weak.upgrade() else { return };
            this.proxies.replace(proxies);
            this.refresh();
        });
    }

    /// Reads the devices from their proxies.
    fn refresh(&self) {
        let mut list: Vec<Device> = self.proxies.borrow().values().map(read).collect();
        list.sort_by(|a, b| a.path.cmp(&b.path));
        self.set_devices(list);
    }

    /// Stores the list, then asks about the next device that waits, or closes the prompt.
    pub(super) fn set_devices(&self, list: Vec<Device>) {
        self.devices.update(list.clone());
        // Plugged out: ask again next time.
        self.dismissed.borrow_mut().retain(|uid| list.iter().any(|d| &d.uid == uid && d.plugged()));
        let prompt = self.prompt.get();
        if let Some(p) = &prompt {
            match list.iter().find(|d| d.uid == p.device.uid) {
                // Keep it while boltd works on it, or to show its error.
                Some(d) if d.pending() || p.busy => {
                    return self.prompt.update(Some(Prompt { device: d.clone(), ..p.clone() }));
                }
                _ => {}
            }
        }
        let dismissed = self.dismissed.borrow().clone();
        let next = list.into_iter().find(|d| d.waits() && !dismissed.contains(&d.uid));
        self.prompt.update(next.map(|device| Prompt { device, busy: false, error: String::new() }));
    }

    /// The user closed the prompt without an answer.
    pub fn dismiss(&self) {
        let Some(p) = self.prompt.get() else { return };
        // A call runs: its result shows the prompt again.
        if p.busy {
            return;
        }
        self.dismissed.borrow_mut().push(p.device.uid);
        self.prompt.set(None);
        self.set_devices(self.devices.get());
    }

    /// Lets the device connect. `always`: boltd stores it, and lets it connect by itself next time.
    pub fn allow(&self, always: bool) {
        let Some(p) = self.prompt.get().filter(|p| !p.busy) else { return };
        let uid = p.device.uid.clone();
        self.prompt.set(Some(Prompt { busy: true, error: String::new(), ..p.clone() }));
        if nirikara_core::is_fake() {
            return super::gallery::fake_allow(self, &uid);
        }
        let call = match always {
            true => self.manager.borrow().clone().map(|m| (m, "EnrollDevice", (uid.as_str(), "default", NO_FLAGS).to_variant())),
            false => self.proxies.borrow().get(&p.device.path).cloned().map(|d| (d, "Authorize", (NO_FLAGS,).to_variant())),
        };
        let Some((proxy, method, args)) = call else { return self.failed(&uid, "boltd is not running.".into()) };
        let weak = self.me.clone();
        nirikara_core::spawn(async move {
            // polkit may ask for a password first: no time limit.
            let result = proxy.call_future(method, Some(&args), gio::DBusCallFlags::NONE, i32::MAX).await;
            let Some(this) = weak.upgrade() else { return };
            match result {
                Ok(_) => this.done(&uid),
                Err(e) => {
                    eprintln!("thunderbolt: {method}: {e}");
                    this.failed(&uid, message(&e));
                }
            }
        });
    }

    /// The device is allowed: ask about the next one.
    pub(super) fn done(&self, uid: &str) {
        if self.prompt.get().is_some_and(|p| p.device.uid == uid) {
            self.prompt.set(None);
        }
        self.set_devices(self.devices.get());
    }

    pub(super) fn failed(&self, uid: &str, error: String) {
        let Some(p) = self.prompt.get().filter(|p| p.device.uid == uid) else { return };
        self.prompt.set(Some(Prompt { busy: false, error, ..p }));
        // Unplugged while boltd worked: close.
        self.set_devices(self.devices.get());
    }
}

#[cfg(test)]
mod tests {
    use super::{Device, Thunderbolt};

    fn dev(uid: &str, status: &str, stored: bool) -> Device {
        Device {
            path: format!("/d/{uid}"),
            uid: uid.into(),
            name: uid.into(),
            vendor: String::new(),
            status: status.into(),
            stored,
        }
    }

    fn asked(tb: &Thunderbolt) -> Option<String> {
        tb.prompt.get().map(|p| p.device.uid)
    }

    #[test]
    fn asks_once_per_plug() {
        let tb = Thunderbolt::empty();
        // Known or authorized devices: no question.
        tb.set_devices(vec![dev("a", "authorized", false), dev("b", "connected", true)]);
        assert_eq!(asked(&tb), None);
        tb.set_devices(vec![dev("c", "connected", false), dev("d", "connected", false)]);
        assert_eq!(asked(&tb).as_deref(), Some("c"));
        // Closed: the next one.
        tb.dismiss();
        assert_eq!(asked(&tb).as_deref(), Some("d"));
        // Allowed elsewhere: nothing left, c was closed.
        tb.set_devices(vec![dev("c", "connected", false), dev("d", "authorized", false)]);
        assert_eq!(asked(&tb), None);
        // Plugged out and in again: asked again.
        tb.set_devices(vec![dev("d", "authorized", false)]);
        tb.set_devices(vec![dev("c", "connected", false), dev("d", "authorized", false)]);
        assert_eq!(asked(&tb).as_deref(), Some("c"));
        // An error stays until the device goes.
        tb.failed("c", "Not authorized.".into());
        tb.set_devices(vec![dev("c", "auth-error", false)]);
        assert_eq!(tb.prompt.get().map(|p| p.error).as_deref(), Some("Not authorized."));
        tb.set_devices(Vec::new());
        assert_eq!(asked(&tb), None);
    }
}
