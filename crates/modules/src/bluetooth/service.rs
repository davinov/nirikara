//! Bluetooth through BlueZ: paired devices, discovery and pairing.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub path: String,
    pub name: String,
    pub icon: String,
    pub connected: bool,
    pub paired: bool,
    /// Battery level in percent, when the device gives it.
    pub battery: Option<u8>,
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
    /// Enter the PIN code for this device (old devices).
    Pin(String),
    /// Enter the 6-digit passkey for this device.
    Passkey(String),
}

impl Prompt {
    /// The agent's reply for a typed code, or `None` if the code is not valid.
    pub fn reply(&self, code: &str) -> Option<glib::Variant> {
        match self {
            // BlueZ: 1 to 16 characters (bytes, on the air).
            Prompt::Pin(_) => (!code.is_empty() && code.len() <= 16).then(|| (code,).to_variant()),
            Prompt::Passkey(_) if (1..=6).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit()) => {
                code.parse::<u32>().ok().map(|n| (n,).to_variant())
            }
            _ => None,
        }
    }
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
    /// The agent's pending question (confirm a code, allow, enter a code), answered by the user.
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
                battery: proxy_of(&obj, "org.bluez.Battery1").and_then(|b| dbus::prop(&b, "Percentage")),
            });
        }
    }
    state.devices.sort_by(|a, b| b.paired.cmp(&a.paired).then(b.connected.cmp(&a.connected)).then(a.name.cmp(&b.name)));
    state
}

/// At this level or lower, a connected device is low.
pub const LOW_BATTERY: u8 = 20;

/// The connected devices that just got low. `notified` keeps the devices already
/// told about; one leaves it when it charges above the threshold or disconnects.
pub fn newly_low<'a>(state: &'a BluetoothState, notified: &mut Vec<String>) -> Vec<&'a Device> {
    let low = |d: &Device| d.connected && d.battery.is_some_and(|b| b <= LOW_BATTERY);
    notified.retain(|p| state.devices.iter().any(|d| &d.path == p && low(d)));
    let new: Vec<_> = state.devices.iter().filter(|d| low(d) && !notified.contains(&d.path)).collect();
    notified.extend(new.iter().map(|d| d.path.clone()));
    new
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
        if nirikara_core::is_fake() {
            return this;
        }
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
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
            // Battery1 comes and goes on a device that stays: on connect and disconnect.
            let r = refresh.clone();
            manager.connect_interface_added(move |m, _, _| r(m));
            let r = refresh.clone();
            manager.connect_interface_removed(move |m, _, _| r(m));
            manager.connect_local("interface-proxy-properties-changed", false, move |args| {
                refresh(&args[0].get().unwrap());
                None
            });
            // Before the agent: it answers only the manager's owner.
            this.manager.replace(Some(manager.clone()));
            if let Err(e) = super::agent::register(&manager.connection(), Rc::downgrade(&this)).await {
                eprintln!("bluetooth: agent: {e}");
            }
        });
        this
    }

    /// BlueZ's unique bus name: the only caller the agent answers.
    pub(super) fn bluez(&self) -> Option<glib::GString> {
        self.manager.borrow().as_ref()?.name_owner()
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
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.discoverable = on && s.powered;
            return self.state.update(s);
        }
        if on && let Some(m) = self.manager.borrow().clone() {
            // Phones that pair with us ask the default agent.
            // shortcut: it stays the default after the page closes; it then refuses
            // incoming pairings, which is what we want while not discoverable.
            let conn = m.connection();
            nirikara_core::spawn(async move { super::agent::request_default(&conn).await });
        }
        for adapter in self.adapters() {
            if on == dbus::prop::<bool>(&adapter, "Discoverable").unwrap_or(false) {
                continue;
            }
            nirikara_core::spawn(async move {
                if let Err(e) = dbus::set_prop(&adapter, "Discoverable", on.to_variant()).await {
                    eprintln!("bluetooth: discoverable: {e}");
                }
            });
        }
    }

    /// Removes a paired device: it must pair again to connect.
    pub fn forget(&self, device_path: &str) {
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.devices.retain(|d| d.path != device_path);
            return self.state.update(s);
        }
        // The adapter is the parent object: /org/bluez/hci0/dev_… → /org/bluez/hci0.
        let Some((adapter_path, _)) = device_path.rsplit_once('/') else { return };
        let Some(adapter) = self.proxy(adapter_path, "org.bluez.Adapter1") else { return };
        let Ok(device) = glib::variant::ObjectPath::try_from(device_path.to_string()) else { return };
        nirikara_core::spawn(async move {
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
                nirikara_core::spawn(async move {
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
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.discovering = on && s.powered;
            return self.state.update(s);
        }
        for adapter in self.adapters() {
            let on = on && dbus::prop(&adapter, "Powered").unwrap_or(false);
            if on == dbus::prop::<bool>(&adapter, "Discovering").unwrap_or(false) {
                continue;
            }
            nirikara_core::spawn(async move {
                dbus::call(&adapter, if on { "StartDiscovery" } else { "StopDiscovery" }, None).await;
            });
        }
    }

    /// Pairs, trusts and connects a device found by discovery.
    pub fn pair(self: &Rc<Self>, device_path: &str) {
        self.pairing.set(Some(Pairing { path: device_path.into(), prompt: None, failed: false, incoming: false }));
        if nirikara_core::is_fake() {
            return super::gallery::fake_pair(self, device_path);
        }
        let Some(dev) = self.proxy(device_path, "org.bluez.Device1") else { return };
        let this = self.clone();
        nirikara_core::spawn(async move {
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
            nirikara_core::spawn(async move { dbus::call(&dev, "CancelPairing", None).await });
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
        if nirikara_core::is_fake()
            && let Some(p) = self.pairing.get()
        {
            super::gallery::fake_paired(self, &p.path);
        }
    }

    /// The user typed the code the device asks for. A code that is not valid does nothing.
    pub fn enter(&self, code: &str) {
        let Some(reply) = self.pairing.get().and_then(|p| p.prompt?.reply(code)) else { return };
        if let Some(call) = self.question.take() {
            call.return_value(Some(&reply));
        }
        self.answer(true);
    }

    pub fn set_powered(&self, on: bool) {
        if nirikara_core::is_fake() {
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
            nirikara_core::spawn(async move {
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
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.devices.iter_mut().filter(|d| d.path == device_path).for_each(|d| d.connected = connect);
            return self.state.update(s);
        }
        let Some(dev) = self.proxy(device_path, "org.bluez.Device1") else { return };
        nirikara_core::spawn(async move {
            dbus::call(&dev, if connect { "Connect" } else { "Disconnect" }, None).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{BluetoothState, Device, Prompt, newly_low};

    #[test]
    fn low_battery_once() {
        let state = |battery, connected| BluetoothState {
            devices: vec![Device {
                path: "/dev_1".into(),
                name: "Mouse".into(),
                icon: String::new(),
                connected,
                paired: true,
                battery,
            }],
            ..Default::default()
        };
        let mut seen = Vec::new();
        let count = |s: &BluetoothState, seen: &mut Vec<String>| newly_low(s, seen).len();
        assert_eq!(count(&state(Some(50), true), &mut seen), 0);
        assert_eq!(count(&state(None, true), &mut seen), 0);
        assert_eq!(count(&state(Some(20), true), &mut seen), 1);
        assert_eq!(count(&state(Some(15), true), &mut seen), 0);
        // Charged again: the next discharge notifies again.
        assert_eq!(count(&state(Some(60), true), &mut seen), 0);
        assert_eq!(count(&state(Some(10), true), &mut seen), 1);
        // Disconnected: no notification, and a new one after it connects again.
        assert_eq!(count(&state(Some(10), false), &mut seen), 0);
        assert_eq!(count(&state(Some(10), true), &mut seen), 1);
    }

    #[test]
    fn typed_codes() {
        let pin = Prompt::Pin("Car Kit".into());
        let key = Prompt::Passkey("Keyboard".into());
        assert_eq!(pin.reply("0000").and_then(|v| v.child_value(0).str().map(String::from)), Some("0000".into()));
        assert!(pin.reply("").is_none());
        assert!(pin.reply(&"1".repeat(16)).is_some());
        assert!(pin.reply(&"1".repeat(17)).is_none());
        assert_eq!(key.reply("012345").map(|v| v.child_value(0).get::<u32>()), Some(Some(12345)));
        assert_eq!(key.reply("999999").map(|v| v.child_value(0).get::<u32>()), Some(Some(999_999)));
        for bad in ["", "1234567", "12a4", "-1", "+5", " 12"] {
            assert!(key.reply(bad).is_none(), "{bad}");
        }
        assert!(Prompt::Confirm("123456".into()).reply("123456").is_none());
    }
}
