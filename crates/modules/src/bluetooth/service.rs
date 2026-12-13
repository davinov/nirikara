//! Bluetooth through BlueZ: paired devices, discovery and pairing.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::{Observable, dbus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: String,
    pub name: String,
    pub icon: String,
    pub connected: bool,
    pub paired: bool,
}

/// What the device asks during pairing.
#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    /// Check that the device shows the same code.
    Confirm(String),
    /// Type this code on the device (keyboards).
    Type(String),
    /// Another device asks to pair, with no code.
    Allow(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pairing {
    pub path: String,
    pub prompt: Option<Prompt>,
    pub failed: bool,
    /// The other device started it: no `Pair` call is waiting.
    pub incoming: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BluetoothState {
    /// An adapter exists.
    pub available: bool,
    pub powered: bool,
    pub discovering: bool,
    /// Other devices can find this computer, by `name`.
    pub discoverable: bool,
    pub name: String,
    /// Paired devices, then the named devices found by discovery.
    pub devices: Vec<Device>,
}

pub struct Bluetooth {
    pub state: Rc<Observable<BluetoothState>>,
    pub pairing: Rc<Observable<Option<Pairing>>>,
    manager: RefCell<Option<gio::DBusObjectManagerClient>>,
    /// The agent's pending `RequestConfirmation`, answered by the user.
    question: RefCell<Option<gio::DBusMethodInvocation>>,
    /// Bluetooth pages showing: discovery runs while one is open.
    scanners: Cell<u32>,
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
            state.discovering |= dbus::prop(&adapter, "Discovering").unwrap_or(false);
            state.discoverable |= dbus::prop(&adapter, "Discoverable").unwrap_or(false);
            state.name = dbus::prop(&adapter, "Alias").unwrap_or_default();
        }
        if let Some(dev) = proxy_of(&obj, "org.bluez.Device1") {
            let paired = dbus::prop::<bool>(&dev, "Paired").unwrap_or(false);
            // Unnamed devices found by discovery are mostly beacons: skip them.
            if !paired && dbus::prop::<String>(&dev, "Name").is_none() {
                continue;
            }
            state.devices.push(Device {
                path: obj.object_path().to_string(),
                name: dbus::prop(&dev, "Alias").unwrap_or_default(),
                icon: dbus::prop::<String>(&dev, "Icon")
                    .map_or("bluetooth-symbolic".into(), |i| format!("{i}-symbolic")),
                connected: dbus::prop(&dev, "Connected").unwrap_or(false),
                paired,
            });
        }
    }
    state.devices.sort_by(|a, b| b.paired.cmp(&a.paired).then(b.connected.cmp(&a.connected)).then(a.name.cmp(&b.name)));
    state
}

impl Bluetooth {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self {
            state: Observable::new(BluetoothState::default()),
            pairing: Observable::new(None),
            manager: RefCell::new(None),
            question: RefCell::new(None),
            scanners: Cell::new(0),
        });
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
            let w = Rc::downgrade(&this);
            let refresh = move |m: &gio::DBusObjectManagerClient| {
                if let Some(this) = w.upgrade() {
                    this.state.update(read(m));
                    this.incoming_done();
                }
            };
            refresh(&manager);
            let r = refresh.clone();
            manager.connect_object_added(move |m, _| r(m));
            let r = refresh.clone();
            manager.connect_object_removed(move |m, _| r(m));
            manager.connect_local("interface-proxy-properties-changed", false, move |args| {
                refresh(&args[0].get().unwrap());
                None
            });
            if let Err(e) = super::agent::register(&manager.connection(), Rc::downgrade(&this)).await {
                eprintln!("bluetooth: agent: {e}");
            }
            this.manager.replace(Some(manager));
        });
        this
    }

    fn proxy(&self, path: &str, iface: &str) -> Option<gio::DBusProxy> {
        self.manager.borrow().as_ref().and_then(|m| DBusObjectManagerExt::interface(m, path, iface))?.downcast().ok()
    }

    fn adapters(&self) -> Vec<gio::DBusProxy> {
        let Some(m) = self.manager.borrow().clone() else { return Vec::new() };
        m.objects().iter().filter_map(|o| proxy_of(o, "org.bluez.Adapter1")).collect()
    }

    /// A Bluetooth page opens (`true`) or closes. While one is open, the adapter
    /// scans, and other devices can find this computer and pair with it.
    pub fn scan(&self, open: bool) {
        let n = self.scanners.get();
        let n = if open { n + 1 } else { n.saturating_sub(1) };
        self.scanners.set(n);
        self.discover(n > 0);
        self.set_discoverable(n > 0);
    }

    /// A Bluetooth page is open: incoming pairing requests get a prompt.
    pub(super) fn visible(&self) -> bool {
        self.scanners.get() > 0
    }

    fn set_discoverable(&self, on: bool) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.discoverable = on && s.powered;
            return self.state.update(s);
        }
        if on && let Some(m) = self.manager.borrow().clone() {
            // Phones that pair with us ask the default agent.
            // shortcut: it stays the default after the page closes; it then refuses
            // incoming pairings, which is what we want while not discoverable.
            let conn = m.connection();
            glib::spawn_future_local(async move { super::agent::request_default(&conn).await });
        }
        for adapter in self.adapters() {
            if on == dbus::prop::<bool>(&adapter, "Discoverable").unwrap_or(false) {
                continue;
            }
            glib::spawn_future_local(async move {
                if let Err(e) = dbus::set_prop(&adapter, "Discoverable", on.to_variant()).await {
                    eprintln!("bluetooth: discoverable: {e}");
                }
            });
        }
    }

    /// Removes a paired device: it must pair again to connect.
    pub fn forget(&self, device_path: &str) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.devices.retain(|d| d.path != device_path);
            return self.state.update(s);
        }
        // The adapter is the parent object: /org/bluez/hci0/dev_… → /org/bluez/hci0.
        let Some((adapter_path, _)) = device_path.rsplit_once('/') else { return };
        let Some(adapter) = self.proxy(adapter_path, "org.bluez.Adapter1") else { return };
        let Ok(device) = glib::variant::ObjectPath::try_from(device_path.to_string()) else { return };
        glib::spawn_future_local(async move {
            dbus::call(&adapter, "RemoveDevice", Some((device,).to_variant())).await;
        });
    }

    /// An incoming pairing ended: the device paired, or it is gone.
    fn incoming_done(&self) {
        let Some(p) = self.pairing.get().filter(|p| p.incoming) else { return };
        let s = self.state.get();
        let device = s.devices.iter().find(|d| d.path == p.path);
        if device.is_none_or(|d| d.paired) && self.question.borrow().is_none() {
            self.pairing.set(None);
            if let Some(dev) = device.and(self.proxy(&p.path, "org.bluez.Device1")) {
                glib::spawn_future_local(async move {
                    if let Err(e) = dbus::set_prop(&dev, "Trusted", true.to_variant()).await {
                        eprintln!("bluetooth: trust: {e}");
                    }
                });
            }
        }
    }

    /// Another device starts pairing while a page is open: track it like ours.
    pub(super) fn begin_incoming(&self, device_path: &str) {
        self.pairing.set(Some(Pairing { path: device_path.into(), prompt: None, failed: false, incoming: true }));
    }

    pub(super) fn device_name(&self, device_path: &str) -> String {
        let s = self.state.get();
        s.devices.iter().find(|d| d.path == device_path).map_or("A device".into(), |d| d.name.clone())
    }

    fn discover(&self, on: bool) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.discovering = on && s.powered;
            return self.state.update(s);
        }
        for adapter in self.adapters() {
            let on = on && dbus::prop(&adapter, "Powered").unwrap_or(false);
            if on == dbus::prop::<bool>(&adapter, "Discovering").unwrap_or(false) {
                continue;
            }
            glib::spawn_future_local(async move {
                dbus::call(&adapter, if on { "StartDiscovery" } else { "StopDiscovery" }, None).await;
            });
        }
    }

    /// Pairs, trusts and connects a device found by discovery.
    pub fn pair(self: &Rc<Self>, device_path: &str) {
        self.pairing.set(Some(Pairing { path: device_path.into(), prompt: None, failed: false, incoming: false }));
        if niri_shell_core::is_fake() {
            return super::fake_pair(self, device_path);
        }
        let Some(dev) = self.proxy(device_path, "org.bluez.Device1") else { return };
        let this = self.clone();
        glib::spawn_future_local(async move {
            // The user may take a while to compare codes: wait up to a minute.
            let paired = dev.call_future("Pair", None, gio::DBusCallFlags::NONE, 60_000).await;
            if let Some(call) = this.question.take() {
                super::agent::cancel(call);
            }
            if let Err(e) = paired {
                eprintln!("bluetooth: pair: {e}");
                return this.pairing.set(this.pairing.get().map(|p| Pairing { prompt: None, failed: true, ..p }));
            }
            this.pairing.set(None);
            if let Err(e) = dbus::set_prop(&dev, "Trusted", true.to_variant()).await {
                eprintln!("bluetooth: trust: {e}");
            }
            dbus::call(&dev, "Connect", None).await;
        });
    }

    /// Stops the pairing in progress.
    pub fn cancel_pairing(&self) {
        let Some(p) = self.pairing.get() else { return };
        self.answer(false);
        self.pairing.set(None);
        if p.incoming {
            return;
        }
        if let Some(dev) = self.proxy(&p.path, "org.bluez.Device1") {
            glib::spawn_future_local(async move { dbus::call(&dev, "CancelPairing", None).await });
        }
    }

    /// Shows a code from the agent; nothing to answer.
    pub(super) fn show_prompt(&self, prompt: Prompt) {
        self.pairing.set(self.pairing.get().map(|p| Pairing { prompt: Some(prompt), ..p }));
    }

    /// Shows a code and waits for the user's answer.
    pub(super) fn ask(&self, prompt: Prompt, call: gio::DBusMethodInvocation) {
        if let Some(old) = self.question.replace(Some(call)) {
            super::agent::cancel(old);
        }
        self.show_prompt(prompt);
    }

    /// The user confirms the code, or not.
    pub fn answer(&self, yes: bool) {
        if let Some(call) = self.question.take() {
            if yes {
                call.return_value(None);
            } else {
                super::agent::cancel(call);
            }
        }
        if !yes {
            return;
        }
        self.pairing.set(self.pairing.get().map(|p| Pairing { prompt: None, ..p }));
        if niri_shell_core::is_fake()
            && let Some(p) = self.pairing.get()
        {
            super::fake_paired(self, &p.path);
        }
    }

    pub fn set_powered(&self, on: bool) {
        if niri_shell_core::is_fake() {
            let mut s = self.state.get();
            s.powered = on;
            s.discovering = on && self.scanners.get() > 0;
            if !on {
                // Like BlueZ: powering off drops every connection.
                s.devices.iter_mut().for_each(|d| d.connected = false);
            }
            return self.state.update(s);
        }
        let scanning = self.scanners.get() > 0;
        for adapter in self.adapters() {
            glib::spawn_future_local(async move {
                if let Err(e) = dbus::set_prop(&adapter, "Powered", on.to_variant()).await {
                    return eprintln!("bluetooth: {e}");
                }
                // A page is open: scan now that the adapter is on.
                if on && scanning {
                    dbus::call(&adapter, "StartDiscovery", None).await;
                }
            });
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
