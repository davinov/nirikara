//! Bluetooth through BlueZ. Shows paired devices only.

// shortcut: no pairing (it needs a BlueZ agent for PIN prompts). Pair once with
// bluetoothctl or blueman; add an agent here if pairing from the shell is wanted.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::{Observable, dbus};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: String,
    pub name: String,
    pub icon: String,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BluetoothState {
    /// An adapter exists.
    pub available: bool,
    pub powered: bool,
    pub devices: Vec<Device>,
}

pub struct Bluetooth {
    pub state: Rc<Observable<BluetoothState>>,
    manager: RefCell<Option<gio::DBusObjectManagerClient>>,
}

fn proxy_of(obj: &gio::DBusObject, iface: &str) -> Option<gio::DBusProxy> {
    DBusObjectExt::interface(obj, iface)?.downcast().ok()
}

fn read(manager: &gio::DBusObjectManagerClient) -> BluetoothState {
    let mut state = BluetoothState::default();
    for obj in manager.objects() {
        if let Some(adapter) = proxy_of(&obj, "org.bluez.Adapter1") {
            state.available = true;
            state.powered |= dbus::prop(&adapter, "Powered").unwrap_or(false);
        }
        if let Some(dev) = proxy_of(&obj, "org.bluez.Device1") {
            if !dbus::prop::<bool>(&dev, "Paired").unwrap_or(false) {
                continue;
            }
            state.devices.push(Device {
                path: obj.object_path().to_string(),
                name: dbus::prop(&dev, "Alias").unwrap_or_default(),
                icon: dbus::prop::<String>(&dev, "Icon")
                    .map_or("bluetooth-symbolic".into(), |i| format!("{i}-symbolic")),
                connected: dbus::prop(&dev, "Connected").unwrap_or(false),
            });
        }
    }
    state.devices.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    state
}

impl Bluetooth {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self { state: Observable::new(BluetoothState::default()), manager: RefCell::new(None) });
        if niri_shell_core::is_fake() {
            return this;
        }
        let weak = Rc::downgrade(&this);
        glib::spawn_future_local(async move {
            let manager = match gio::DBusObjectManagerClient::new_for_bus_future(
                gio::BusType::System,
                gio::DBusObjectManagerClientFlags::NONE,
                "org.bluez",
                "/",
            )
            .await
            {
                Ok(m) => m,
                Err(e) => return eprintln!("bluetooth: {e}"),
            };
            let Some(this) = weak.upgrade() else { return };
            let state = this.state.clone();
            let refresh = move |m: &gio::DBusObjectManagerClient| state.update(read(m));
            refresh(&manager);
            let r = refresh.clone();
            manager.connect_object_added(move |m, _| r(m));
            let r = refresh.clone();
            manager.connect_object_removed(move |m, _| r(m));
            manager.connect_local("interface-proxy-properties-changed", false, move |args| {
                refresh(&args[0].get().unwrap());
                None
            });
            this.manager.replace(Some(manager));
        });
        this
    }

    fn proxy(&self, path: &str, iface: &str) -> Option<gio::DBusProxy> {
        self.manager.borrow().as_ref().and_then(|m| DBusObjectManagerExt::interface(m, path, iface))?.downcast().ok()
    }

    pub fn set_powered(&self, on: bool) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.powered = on;
            if !on {
                // Like BlueZ: powering off drops every connection.
                s.devices.iter_mut().for_each(|d| d.connected = false);
            }
            return self.state.update(s);
        }
        let Some(m) = self.manager.borrow().clone() else { return };
        for obj in m.objects() {
            if let Some(adapter) = proxy_of(&obj, "org.bluez.Adapter1") {
                glib::spawn_future_local(async move {
                    if let Err(e) = dbus::set_prop(&adapter, "Powered", on.to_variant()).await {
                        eprintln!("bluetooth: {e}");
                    }
                });
            }
        }
    }

    pub fn set_connected(&self, device_path: &str, connect: bool) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.devices.iter_mut().filter(|d| d.path == device_path).for_each(|d| d.connected = connect);
            return self.state.update(s);
        }
        let Some(dev) = self.proxy(device_path, "org.bluez.Device1") else { return };
        glib::spawn_future_local(async move {
            dbus::call(&dev, if connect { "Connect" } else { "Disconnect" }, None).await;
        });
    }
}
