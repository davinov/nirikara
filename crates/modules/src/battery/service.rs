//! Battery through UPower's display device.

use gtk::{gio, glib};
use niri_shell_core::{Observable, dbus};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BatteryState {
    pub present: bool,
    pub percent: f64,
    pub charging: bool,
    /// Symbolic icon name chosen by UPower.
    pub icon: String,
}

pub struct Battery {
    pub state: Rc<Observable<BatteryState>>,
}

impl Battery {
    pub fn new() -> Rc<Self> {
        let state = Observable::new(BatteryState::default());
        let s = state.clone();
        glib::spawn_future_local(async move {
            let proxy = match dbus::proxy(
                gio::BusType::System,
                "org.freedesktop.UPower",
                "/org/freedesktop/UPower/devices/DisplayDevice",
                "org.freedesktop.UPower.Device",
            )
            .await
            {
                Ok(p) => p,
                Err(e) => return eprintln!("battery: {e}"),
            };
            let read = move |p: &gio::DBusProxy| {
                // UPower states: 1 charging, 4 fully charged, 5 pending charge.
                let st: u32 = dbus::prop(p, "State").unwrap_or(0);
                s.update(BatteryState {
                    present: dbus::prop(p, "IsPresent").unwrap_or(false),
                    percent: dbus::prop(p, "Percentage").unwrap_or(0.0),
                    charging: matches!(st, 1 | 4 | 5),
                    icon: dbus::prop(p, "IconName").unwrap_or_default(),
                });
            };
            read(&proxy);
            dbus::on_props_changed(&proxy, read);
            std::mem::forget(proxy); // lives as long as the shell
        });
        Rc::new(Self { state })
    }
}
