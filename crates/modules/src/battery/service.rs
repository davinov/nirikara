//! Battery through UPower: the display device for the level and the power,
//! and the batteries themselves for their health and their history.
//! With several batteries, all values are for all of them together.
//! Also the battery of wireless devices, like a mouse with a USB receiver.

use gtk::gio;
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::rc::Rc;

/// The time span of the history.
pub const HISTORY_SECS: u32 = 6 * 3600;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BatteryState {
    pub present: bool,
    pub percent: f64,
    pub charging: bool,
    /// Plugged in and full, or no longer charging.
    pub full: bool,
    /// Symbolic icon name chosen by UPower.
    pub icon: String,
    /// Power in or out of the battery, in watts. 0 when unknown.
    pub rate: f64,
    /// Seconds left, 0 when unknown.
    pub time_to_empty: i64,
    pub time_to_full: i64,
    /// Health: the full charge now, as a percent of the design. 0 when unknown.
    pub capacity: f64,
    /// UPower's warning level: 3 low, 4 critical, 5 action. UPower picks the thresholds.
    pub warning_level: u32,
    /// A battery can stop charging early, to keep it healthy.
    pub charge_limit_supported: bool,
    /// The limit is on, for all batteries that support it.
    pub charge_limit: bool,
}

/// A wireless device with a battery, like a mouse or a keyboard.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Peripheral {
    /// UPower's object path.
    pub path: String,
    pub name: String,
    /// Symbolic icon of the device, not of its battery.
    pub icon: String,
    pub percent: f64,
}

/// The level at or below which a device is low, like Bluetooth devices.
pub const LOW_PERIPHERAL: f64 = crate::bluetooth::LOW_BATTERY as f64;

/// A level in the history: unix time in seconds and percent.
pub type Point = (i64, f64);

pub struct Battery {
    pub state: Rc<Observable<BatteryState>>,
    /// The level over the last [`HISTORY_SECS`], oldest first.
    pub history: Rc<Observable<Vec<Point>>>,
    /// Wireless devices that Bluetooth does not show already.
    pub peripherals: Rc<Observable<Vec<Peripheral>>>,
    /// The battery, when there is only one: the display device has no history.
    device: Rc<RefCell<Option<gio::DBusProxy>>>,
    /// The batteries that power the computer.
    batteries: Rc<RefCell<Vec<gio::DBusProxy>>>,
}

impl Battery {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(BatteryState::default());
        let history = Observable::new(Vec::new());
        let peripherals = Observable::new(Vec::new());
        let device = Rc::new(RefCell::new(None));
        let batteries: Rc<RefCell<Vec<gio::DBusProxy>>> = Rc::default();
        let (s, d, h, list) = (state.clone(), device.clone(), history.clone(), batteries.clone());
        let (per, per_list) = (peripherals.clone(), Rc::<RefCell<Vec<gio::DBusProxy>>>::default());
        nirikara_core::spawn(async move {
            let proxy = match upower_device("/org/freedesktop/UPower/devices/DisplayDevice").await {
                Ok(p) => p,
                Err(e) => return eprintln!("battery: {e}"),
            };
            let st = s.clone();
            let read = move |p: &gio::DBusProxy| {
                // UPower states: 1 charging, 4 fully charged, 5 pending charge.
                let state: u32 = dbus::prop(p, "State").unwrap_or(0);
                st.update(BatteryState {
                    present: dbus::prop(p, "IsPresent").unwrap_or(false),
                    percent: dbus::prop(p, "Percentage").unwrap_or(0.0),
                    charging: matches!(state, 1 | 4 | 5),
                    full: matches!(state, 4 | 5),
                    icon: dbus::prop(p, "IconName").unwrap_or_default(),
                    rate: dbus::prop(p, "EnergyRate").unwrap_or(0.0),
                    time_to_empty: dbus::prop(p, "TimeToEmpty").unwrap_or(0),
                    time_to_full: dbus::prop(p, "TimeToFull").unwrap_or(0),
                    warning_level: dbus::prop(p, "WarningLevel").unwrap_or(0),
                    ..st.get()
                });
            };
            read(&proxy);
            dbus::on_props_changed(&proxy, read);
            std::mem::forget(proxy); // lives as long as the shell

            let Ok(upower) = dbus::proxy(gio::BusType::System, "org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower").await else { return };
            // A battery can be plugged in or pulled out while the shell runs.
            let u = upower.clone(); // lives as long as the shell, like the display device
            let refresh = Rc::new(move || nirikara_core::spawn(watch_devices(u.clone(), list.clone(), s.clone(), d.clone(), h.clone(), per_list.clone(), per.clone())));
            refresh();
            for signal in ["DeviceAdded", "DeviceRemoved"] {
                let r = refresh.clone();
                dbus::on_signal(&upower, signal, move |_| r());
            }
        });
        Rc::new(Self { state, history, peripherals, device, batteries })
    }

    /// Turns the charge limit on or off, on each battery that supports it.
    /// UPower may ask for a password first. Calls `done` when UPower replied.
    pub fn set_charge_limit(&self, on: bool, done: impl FnOnce() + 'static) {
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.charge_limit = on && s.charge_limit_supported;
            self.state.update(s);
            return done();
        }
        let batteries: Vec<gio::DBusProxy> = self.batteries.borrow().iter().filter(|p| dbus::prop(p, "ChargeThresholdSupported").unwrap_or(false)).cloned().collect();
        let state = self.state.clone();
        nirikara_core::spawn(async move {
            for p in batteries {
                // No timeout: the user may take time to type the password.
                let call = p.call_future("EnableChargeThreshold", Some(&(on,).to_variant()), gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, i32::MAX);
                if let Err(e) = call.await {
                    eprintln!("battery: charge limit: {e}");
                    // Show the real value again: the switch moved, but the battery did not change.
                    state.set(state.get());
                    break;
                }
            }
            done();
        });
    }

    /// Reads the history again. UPower keeps it, so it survives a restart of the shell.
    pub fn load_history(&self) {
        if let Some(device) = self.device.borrow().clone() {
            load_history(device, self.history.clone());
        }
    }
}

fn load_history(device: gio::DBusProxy, history: Rc<Observable<Vec<Point>>>) {
    nirikara_core::spawn(async move {
        let args = ("charge", HISTORY_SECS, 200u32).to_variant();
        match device.call_future("GetHistory", Some(&args), gio::DBusCallFlags::NONE, -1).await {
            Ok(v) => match v.get::<(Vec<(u32, f64, u32)>,)>() {
                Some((points,)) => history.update(clean(points)),
                None => eprintln!("battery: unexpected history {v}"),
            },
            Err(e) => eprintln!("battery: history: {e}"),
        }
    });
}

/// Finds the batteries and the wireless devices again, and follows them.
/// Keeps a history only with one battery.
async fn watch_devices(
    upower: gio::DBusProxy,
    list: Rc<RefCell<Vec<gio::DBusProxy>>>,
    state: Rc<Observable<BatteryState>>,
    device: Rc<RefCell<Option<gio::DBusProxy>>>,
    history: Rc<Observable<Vec<Point>>>,
    per_list: Rc<RefCell<Vec<gio::DBusProxy>>>,
    peripherals: Rc<Observable<Vec<Peripheral>>>,
) {
    let (found, others) = find_devices(&upower).await;
    for p in &others {
        let (l, out) = (per_list.clone(), peripherals.clone());
        dbus::on_props_changed(p, move |_| out.update(read_peripherals(&l.borrow())));
    }
    peripherals.update(read_peripherals(&others));
    per_list.replace(others);
    for p in &found {
        // The handler reads the shared list: an old proxy that is dropped takes its handler with it.
        let (l, st) = (list.clone(), state.clone());
        dbus::on_props_changed(p, move |_| read_health(&l.borrow(), &st));
    }
    read_health(&found, &state);
    // shortcut: no graph with several batteries. UPower keeps one history per battery,
    // and adding them up needs weights and shared timestamps. Do it if users ask.
    let one = if let [battery] = found.as_slice() { Some(battery.clone()) } else { None };
    match &one {
        Some(battery) => load_history(battery.clone(), history),
        None => history.update(Vec::new()),
    }
    device.replace(one);
    list.replace(found);
}

fn read_health(batteries: &[gio::DBusProxy], state: &Observable<BatteryState>) {
    let mut b = state.get();
    b.capacity = health(batteries.iter().map(|p| (dbus::prop(p, "EnergyFull").unwrap_or(0.0), dbus::prop(p, "EnergyFullDesign").unwrap_or(0.0))));
    (b.charge_limit_supported, b.charge_limit) = charge_limit(batteries.iter().map(|p| (dbus::prop(p, "ChargeThresholdSupported").unwrap_or(false), dbus::prop(p, "ChargeThresholdEnabled").unwrap_or(false))));
    state.update(b);
}

fn read_peripherals(proxies: &[gio::DBusProxy]) -> Vec<Peripheral> {
    proxies
        .iter()
        .filter(|p| dbus::prop(p, "IsPresent").unwrap_or(false))
        .filter_map(|p| {
            let kind: u32 = dbus::prop(p, "Type")?;
            let model: String = dbus::prop(p, "Model").unwrap_or_default();
            Some(Peripheral {
                path: p.object_path().to_string(),
                name: if model.trim().is_empty() { kind_name(kind).into() } else { model.trim().into() },
                icon: kind_icon(kind).into(),
                percent: dbus::prop(p, "Percentage").unwrap_or(0.0),
            })
        })
        .collect()
}

async fn upower_device(path: &str) -> Result<gio::DBusProxy, gtk::glib::Error> {
    dbus::proxy(gio::BusType::System, "org.freedesktop.UPower", path, "org.freedesktop.UPower.Device").await
}

/// The batteries that power the computer, and the wireless devices.
async fn find_devices(upower: &gio::DBusProxy) -> (Vec<gio::DBusProxy>, Vec<gio::DBusProxy>) {
    let (mut batteries, mut others) = (Vec::new(), Vec::new());
    let Ok(reply) = upower.call_future("EnumerateDevices", None, gio::DBusCallFlags::NONE, -1).await else { return (batteries, others) };
    let Some((paths,)) = reply.get::<(Vec<gtk::glib::variant::ObjectPath>,)>() else { return (batteries, others) };
    for path in paths {
        let Ok(p) = upower_device(path.as_str()).await else { continue };
        let kind = dbus::prop::<u32>(&p, "Type").unwrap_or(0);
        let power_supply = dbus::prop(&p, "PowerSupply").unwrap_or(false);
        // Type 2 is a battery.
        if kind == 2 && power_supply {
            batteries.push(p);
        } else if is_peripheral(kind, power_supply, &dbus::prop::<String>(&p, "NativePath").unwrap_or_default()) {
            others.push(p);
        }
    }
    (batteries, others)
}

/// A wireless device to show: an input or audio device with its own battery.
/// Not a phone, not the charger. Bluetooth already shows the devices that
/// UPower gets from BlueZ.
fn is_peripheral(kind: u32, power_supply: bool, native_path: &str) -> bool {
    !power_supply && !native_path.starts_with("/org/bluez/") && !kind_icon(kind).is_empty()
}

/// The icon of a UPower device type, empty for the types we do not show.
fn kind_icon(kind: u32) -> &'static str {
    match kind {
        5 => "input-mouse-symbolic",
        6 => "input-keyboard-symbolic",
        10 | 13 => "input-tablet-symbolic",
        12 => "input-gaming-symbolic",
        14 => "input-touchpad-symbolic",
        17 => "audio-headset-symbolic",
        19 => "audio-headphones-symbolic",
        22 => "input-gaming-symbolic",
        _ => "",
    }
}

/// A name for a device that has no model name.
fn kind_name(kind: u32) -> &'static str {
    match kind {
        5 => "Mouse",
        6 => "Keyboard",
        10 => "Tablet",
        12 => "Game Controller",
        13 => "Pen",
        14 => "Touchpad",
        17 => "Headset",
        19 => "Headphones",
        22 => "Remote Control",
        _ => "Device",
    }
}

/// The devices that just got low: each one once, and again only after it
/// charged above the level or came back.
pub fn newly_low<'a>(devices: &'a [Peripheral], notified: &mut Vec<String>) -> Vec<&'a Peripheral> {
    let low = |d: &Peripheral| d.percent > 0.0 && d.percent <= LOW_PERIPHERAL;
    notified.retain(|p| devices.iter().any(|d| &d.path == p && low(d)));
    let new: Vec<_> = devices.iter().filter(|d| low(d) && !notified.contains(&d.path)).collect();
    notified.extend(new.iter().map(|d| d.path.clone()));
    new
}

/// Health of all batteries together: their full energy now, as a percent of
/// their design. Takes (full, design) in Wh for each battery. 0 when unknown.
fn health(energies: impl Iterator<Item = (f64, f64)>) -> f64 {
    let (full, design) = energies.fold((0.0, 0.0), |(f, d), (full, design)| (f + full, d + design));
    if design > 0.0 { full / design * 100.0 } else { 0.0 }
}

/// The charge limit of all batteries together. Takes (supported, enabled) for
/// each battery. Gives (supported, enabled): supported when one battery
/// supports it, enabled when it is on for all of those.
fn charge_limit(batteries: impl Iterator<Item = (bool, bool)>) -> (bool, bool) {
    let enabled: Vec<bool> = batteries.filter(|&(supported, _)| supported).map(|(_, enabled)| enabled).collect();
    (!enabled.is_empty(), !enabled.is_empty() && enabled.iter().all(|&e| e))
}

/// UPower's history, newest first, with unknown states (0) and empty levels:
/// keeps the known levels, oldest first.
fn clean(points: Vec<(u32, f64, u32)>) -> Vec<Point> {
    let mut out: Vec<Point> = points.into_iter().filter(|&(t, v, state)| t > 0 && v > 0.0 && state != 0).map(|(t, v, _)| (i64::from(t), v)).collect();
    out.sort_by_key(|p| p.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_oldest_first_without_unknown_points() {
        let raw = vec![(300, 70.0, 2), (200, 0.0, 0), (100, 80.0, 2), (150, 75.0, 0)];
        assert_eq!(clean(raw), vec![(100, 80.0), (300, 70.0)]);
    }

    #[test]
    fn peripherals_are_wireless_devices_not_from_bluetooth() {
        // A mouse with a USB receiver.
        assert!(is_peripheral(5, false, "hidpp_battery_0"));
        assert!(is_peripheral(6, false, "hidpp_battery_1"));
        // The same mouse through BlueZ: the Bluetooth page shows it.
        assert!(!is_peripheral(5, false, "/org/bluez/hci0/dev_00_11_22_33_44_55"));
        // The laptop's battery, the charger and a phone.
        assert!(!is_peripheral(2, true, "BAT0"));
        assert!(!is_peripheral(1, true, "AC"));
        assert!(!is_peripheral(8, false, "phone"));
    }

    #[test]
    fn low_peripheral_once() {
        let mouse = |percent| vec![Peripheral { path: "/mouse".into(), name: "Mouse".into(), icon: String::new(), percent }];
        let mut seen = Vec::new();
        let count = |d: &[Peripheral], seen: &mut Vec<String>| newly_low(d, seen).len();
        assert_eq!(count(&mouse(50.0), &mut seen), 0);
        assert_eq!(count(&mouse(20.0), &mut seen), 1);
        assert_eq!(count(&mouse(15.0), &mut seen), 0);
        // Charged again: the next discharge notifies again.
        assert_eq!(count(&mouse(60.0), &mut seen), 0);
        assert_eq!(count(&mouse(10.0), &mut seen), 1);
        // Gone, then back: a new notification.
        assert_eq!(count(&[], &mut seen), 0);
        assert_eq!(count(&mouse(10.0), &mut seen), 1);
    }

    #[test]
    fn health_weighs_each_battery_by_its_size() {
        // 20 of 24 Wh and 60 of 72 Wh: 80 of 96 Wh.
        assert_eq!(health([(20.0, 24.0), (60.0, 72.0)].into_iter()).round(), 83.0);
        assert_eq!(health(std::iter::empty()), 0.0);
    }

    #[test]
    fn charge_limit_is_on_when_all_batteries_that_support_it_have_it() {
        assert_eq!(charge_limit(std::iter::empty()), (false, false));
        assert_eq!(charge_limit([(false, false)].into_iter()), (false, false));
        // The battery without support does not count.
        assert_eq!(charge_limit([(true, true), (false, false)].into_iter()), (true, true));
        assert_eq!(charge_limit([(true, true), (true, false)].into_iter()), (true, false));
    }
}
