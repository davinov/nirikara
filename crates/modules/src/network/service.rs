//! Wi-Fi, wired and VPN state through `nmcli`.
//! `nmcli monitor` tells us when to read again.

use gtk::glib;
use nirikara_core::{Observable, cmd};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Primary {
    #[default]
    None,
    Wired,
    Wifi {
        ssid: String,
        signal: u8,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessPoint {
    pub ssid: String,
    pub signal: u8,
    pub secure: bool,
    pub active: bool,
    /// A saved connection exists, so no password is needed.
    pub known: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vpn {
    pub name: String,
    pub active: bool,
}

/// A Wi-Fi hotspot that this computer runs.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Hotspot {
    pub uuid: String,
    pub ssid: String,
    /// Empty for an open network, or when NetworkManager does not tell us.
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct NetworkState {
    /// A Wi-Fi adapter exists.
    pub wifi_device: bool,
    pub wifi_enabled: bool,
    pub primary: Primary,
    pub access_points: Vec<AccessPoint>,
    pub vpns: Vec<Vpn>,
    /// NetworkManager found a captive portal: the user must sign in on a web page.
    pub portal: bool,
    /// The Wi-Fi device that can run a hotspot, if any.
    pub hotspot_device: Option<String>,
    /// The hotspot, while it runs.
    pub hotspot: Option<Hotspot>,
}

pub struct Network {
    pub state: Rc<Observable<NetworkState>>,
    /// Why the hotspot did not start, until the next try.
    pub hotspot_error: Rc<Observable<Option<String>>>,
    pending: Cell<bool>,
}

/// Splits one line of `nmcli -t` output. nmcli escapes `:` and `\` with `\`.
fn split_terse(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => fields.last_mut().unwrap().extend(chars.next()),
            ':' => fields.push(String::new()),
            c => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

fn rows(out: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    out.lines().filter(|l| !l.is_empty()).map(split_terse)
}

/// Reads `nmcli -t -f a,b connection show` style output: one `name:value` per line.
fn field(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(|v| split_terse(v).join(":"))
}

/// The Wi-Fi devices: name, and UUID of the active connection (empty if none).
fn wifi_devices(devices: &str) -> Vec<(String, String)> {
    rows(devices)
        .filter_map(|f| match &f[..] {
            [dev, kind, _, _, uuid] if kind == "wifi" => Some((dev.clone(), uuid.clone())),
            _ => None,
        })
        .collect()
}

/// The `devices` lines, without the device that runs the connection `uuid`.
fn without_connection(devices: &str, uuid: Option<&str>) -> String {
    let Some(uuid) = uuid else { return devices.into() };
    devices.lines().filter(|l| split_terse(l).last().map(String::as_str) != Some(uuid)).collect::<Vec<_>>().join("\n")
}

fn parse(radio: &str, connectivity: &str, devices: &str, aps: &str, conns: &str) -> NetworkState {
    let saved: Vec<Vec<String>> = rows(conns).collect();
    let mut access_points: Vec<AccessPoint> = Vec::new();
    for f in rows(aps) {
        let [in_use, ssid, signal, security] = &f[..] else { continue };
        if ssid.is_empty() {
            continue;
        }
        let ap = AccessPoint {
            ssid: ssid.clone(),
            signal: signal.parse().unwrap_or(0),
            secure: !security.is_empty() && security != "--",
            active: in_use == "*",
            known: saved.iter().any(|c| c[0] == *ssid && c[1] == "802-11-wireless"),
        };
        // The same SSID shows once per access point: keep the best one.
        match access_points.iter_mut().find(|a| a.ssid == ap.ssid) {
            Some(a) if ap.active || (!a.active && ap.signal > a.signal) => *a = ap,
            Some(_) => {}
            None => access_points.push(ap),
        }
    }
    access_points.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));

    let mut primary = Primary::None;
    for f in rows(devices) {
        let [_dev, kind, state, _conn, _uuid] = &f[..] else { continue };
        if state != "connected" {
            continue;
        }
        match kind.as_str() {
            "ethernet" => primary = Primary::Wired,
            "wifi" if primary == Primary::None => {
                let active = access_points.iter().find(|a| a.active);
                primary = Primary::Wifi {
                    ssid: active.map(|a| a.ssid.clone()).unwrap_or_else(|| _conn.clone()),
                    signal: active.map_or(0, |a| a.signal),
                };
            }
            _ => {}
        }
    }

    let vpns = saved
        .iter()
        .filter(|c| c.len() == 3 && (c[1] == "vpn" || c[1] == "wireguard"))
        .map(|c| Vpn { name: c[0].clone(), active: c[2] == "yes" })
        .collect();

    let wifi_device = !wifi_devices(devices).is_empty();
    NetworkState {
        wifi_device,
        wifi_enabled: radio.trim() == "enabled",
        primary,
        access_points,
        vpns,
        portal: connectivity.trim() == "portal",
        ..Default::default()
    }
}

impl Network {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self {
            state: Observable::new(NetworkState::default()),
            hotspot_error: Observable::new(None),
            pending: Cell::new(false),
        });
        // The gallery sets fake data: do not read the real state over it.
        if nirikara_core::is_fake() {
            return this;
        }
        this.refresh();
        let weak = Rc::downgrade(&this);
        cmd::watch_lines(&["nmcli", "monitor"], move |_| {
            let Some(this) = weak.upgrade() else { return false };
            this.refresh_soon();
            true
        });
        this
    }

    /// nmcli monitor prints bursts of lines: read once per burst.
    fn refresh_soon(self: &Rc<Self>) {
        if self.pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if let Some(this) = weak.upgrade() {
                this.pending.set(false);
                this.refresh();
            }
        });
    }

    pub fn refresh(&self) {
        let state = self.state.clone();
        nirikara_core::spawn(async move {
            let radio = cmd::run(&["nmcli", "radio", "wifi"]).await.unwrap_or_default();
            let connectivity = cmd::run(&["nmcli", "-t", "-f", "CONNECTIVITY", "general"]).await.unwrap_or_default();
            let devices = cmd::run(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION,CON-UUID", "device"]).await;
            let aps = cmd::run(&[
                "nmcli",
                "-t",
                "-f",
                "IN-USE,SSID,SIGNAL,SECURITY",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ])
            .await
            .unwrap_or_default();
            let conns = cmd::run(&["nmcli", "-t", "-f", "NAME,TYPE,ACTIVE", "connection", "show"]).await;
            // No NetworkManager (or it stopped): show the default (disconnected) state.
            // `nmcli monitor` keeps running and prints a line when it comes back.
            let (Ok(devices), Ok(conns)) = (devices, conns) else {
                return state.update(NetworkState::default());
            };
            let (mut hotspot_device, mut hotspot) = (None, None);
            for (dev, uuid) in wifi_devices(&devices) {
                let ap = cmd::run(&["nmcli", "-t", "-f", "WIFI-PROPERTIES.AP", "device", "show", &dev]).await;
                if hotspot_device.is_none() && ap.is_ok_and(|o| field(&o, "WIFI-PROPERTIES.AP").as_deref() == Some("yes")) {
                    hotspot_device = Some(dev);
                }
                if hotspot.is_none() && !uuid.is_empty() {
                    hotspot = read_hotspot(&uuid).await;
                }
            }
            // The card that runs the hotspot is not connected to a network: leave it out.
            // Another Wi-Fi card can still be connected.
            let others = without_connection(&devices, hotspot.as_ref().map(|h| h.uuid.as_str()));
            let wifi_device = !wifi_devices(&devices).is_empty();
            state.update(NetworkState {
                wifi_device,
                hotspot_device,
                hotspot,
                ..parse(&radio, &connectivity, &others, &aps, &conns)
            });
        });
    }

    /// Asks for a new Wi-Fi scan. Results arrive through `nmcli monitor`.
    pub fn scan(&self) {
        cmd::spawn(&["nmcli", "device", "wifi", "rescan"]);
    }

    pub fn set_wifi_enabled(&self, on: bool) {
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.wifi_enabled = on;
            return self.state.update(s);
        }
        cmd::spawn(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]);
    }

    /// Connects to a Wi-Fi network. `on_done` gets the error text on failure.
    /// A secured network asks its password through the secret agent.
    pub fn connect_wifi(&self, ap: &AccessPoint, on_done: impl FnOnce(Result<(), String>) + 'static) {
        let ssid = ap.ssid.clone();
        let known = ap.known;
        nirikara_core::spawn(async move {
            let res = if known {
                cmd::run(&["nmcli", "connection", "up", "id", &ssid]).await
            } else {
                cmd::run(&["nmcli", "device", "wifi", "connect", &ssid]).await
            };
            on_done(res.map(|_| ()));
        });
    }

    /// Starts or stops the hotspot. NetworkManager reuses the hotspot it made before, with the same password.
    pub fn set_hotspot(&self, on: bool) {
        let s = self.state.get();
        if nirikara_core::is_fake() {
            let mut s = s;
            s.hotspot = on.then(|| Hotspot { uuid: "1".into(), ssid: "Laptop".into(), password: "tulip-garden-42".into() });
            return self.state.update(s);
        }
        self.hotspot_error.update(None);
        match (on, s.hotspot, s.hotspot_device) {
            // NetworkManager starts dnsmasq to give addresses to the devices that join.
            // Without it, the hotspot stops at once with an unclear error.
            (true, None, Some(_)) if glib::find_program_in_path("dnsmasq").is_none() => {
                self.hotspot_error.update(Some("Install dnsmasq to share this connection.".into()));
            }
            (true, None, Some(dev)) => {
                let error = self.hotspot_error.clone();
                nirikara_core::spawn(async move {
                    // A hotspot needs the Wi-Fi radio.
                    if !s.wifi_enabled {
                        let _ = cmd::run(&["nmcli", "radio", "wifi", "on"]).await;
                    }
                    if let Err(e) = cmd::run(&["nmcli", "device", "wifi", "hotspot", "ifname", &dev]).await {
                        error.update(Some(e));
                    }
                });
            }
            (false, Some(h), _) => cmd::spawn(&["nmcli", "connection", "down", "uuid", &h.uuid]),
            _ => {}
        }
    }

    /// Turns a saved connection (Wi-Fi or VPN) on or off.
    pub fn set_connection(&self, name: &str, up: bool) {
        if nirikara_core::is_fake() {
            let mut s = self.state.get();
            s.vpns.iter_mut().filter(|v| v.name == name).for_each(|v| v.active = up);
            return self.state.update(s);
        }
        cmd::spawn(&["nmcli", "connection", if up { "up" } else { "down" }, "id", name]);
    }
}

/// The active connection `uuid`, if it is a hotspot (Wi-Fi in access point mode).
async fn read_hotspot(uuid: &str) -> Option<Hotspot> {
    let out = cmd::run(&["nmcli", "-t", "-f", "802-11-wireless.mode,802-11-wireless.ssid", "connection", "show", "uuid", uuid])
        .await
        .ok()?;
    if field(&out, "802-11-wireless.mode")? != "ap" {
        return None;
    }
    // Only now ask for the password: we do not read the ones of other networks.
    let secret = cmd::run(&["nmcli", "-s", "-t", "-f", "802-11-wireless-security.psk", "connection", "show", "uuid", uuid])
        .await
        .unwrap_or_default();
    Some(Hotspot {
        uuid: uuid.into(),
        ssid: field(&out, "802-11-wireless.ssid").unwrap_or_default(),
        password: field(&secret, "802-11-wireless-security.psk").unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_escaped_fields() {
        assert_eq!(split_terse(r"a\:b:c\\d:"), vec!["a:b", r"c\d", ""]);
    }

    #[test]
    fn parses_state() {
        let s = parse(
            "enabled\n",
            "full\n",
            "wlan0:wifi:connected:Home:42\neth0:ethernet:unavailable::\nlo:loopback:connected (externally):lo:7\n",
            "*:Home:70:WPA2\n:Home:90:WPA2\n:Cafe:40:\n::30:WPA2\n",
            "Home:802-11-wireless:yes\nwork:vpn:no\nwg0:wireguard:yes\n",
        );
        assert!(s.wifi_device && s.wifi_enabled && !s.portal);
        assert_eq!(s.primary, Primary::Wifi { ssid: "Home".into(), signal: 70 });
        assert_eq!(s.access_points.len(), 2);
        assert!(s.access_points[0].active && s.access_points[0].known);
        assert!(!s.access_points[1].secure && !s.access_points[1].known);
        assert_eq!(s.vpns, vec![Vpn { name: "work".into(), active: false }, Vpn { name: "wg0".into(), active: true }]);
    }

    #[test]
    fn parses_portal() {
        let s = parse(
            "enabled\n",
            "portal\n",
            "wlan0:wifi:connected:Hotel:42\n",
            "*:Hotel:60:\n",
            "Hotel:802-11-wireless:yes\n",
        );
        assert!(s.portal);
        assert_eq!(s.primary, Primary::Wifi { ssid: "Hotel".into(), signal: 60 });
    }

    #[test]
    fn reads_fields() {
        let out = "802-11-wireless.mode:ap\n802-11-wireless.ssid:My\\:Net\n";
        assert_eq!(field(out, "802-11-wireless.mode").as_deref(), Some("ap"));
        assert_eq!(field(out, "802-11-wireless.ssid").as_deref(), Some("My:Net"));
        assert_eq!(field(out, "802-11-wireless-security.psk"), None);
        let devices = "wlan0:wifi:connected:Hotspot:1\nwlan1:wifi:connected:Home:2\n";
        assert_eq!(without_connection(devices, Some("1")), "wlan1:wifi:connected:Home:2");
        assert_eq!(wifi_devices("wlan0:wifi:connected:Home:42\neth0:ethernet:unavailable::\n"), vec![("wlan0".into(), "42".into())]);
    }
}
