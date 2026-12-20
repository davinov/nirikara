//! Low battery notifications, like GNOME: one when the battery is low, an
//! urgent one when it is critical. UPower picks the levels.

use super::{Battery, BatteryState};
use crate::notifications::Notifications;
use crate::power_profiles::PowerProfiles;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Warning {
    None,
    Low,
    Critical,
}

/// The notification to show, from UPower's warning level.
fn warning(b: &BatteryState) -> Warning {
    match b.warning_level {
        _ if b.charging || !b.present => Warning::None,
        3 => Warning::Low,
        4 | 5 => Warning::Critical,
        _ => Warning::None,
    }
}

/// The button of the critical notification. None without
/// power-profiles-daemon, or when power saver is already on.
fn saver_actions(profiles: &PowerProfiles) -> &'static [(&'static str, &'static str)] {
    if profiles.active.get().is_some_and(|p| p != "power-saver") { &[("power-saver", "Power Saver")] } else { &[] }
}

/// The notification on screen and the service that shows it. The ids
/// start again at 1 when the notifications module restarts, so an id is
/// only good with its own service.
type Shown = Option<(Weak<Notifications>, u32)>;

/// The service and id of the shown notification, while that service still runs.
fn live(shown: &Shown) -> Option<(Rc<Notifications>, u32)> {
    let (weak, id) = shown.as_ref()?;
    let notes = weak.upgrade()?;
    crate::notifications::current().filter(|c| Rc::ptr_eq(c, &notes)).map(|_| (notes, *id))
}

/// Posts a notification when the level goes down, and closes it when the
/// charger is plugged in. It does not come back for the same level.
pub fn watch(battery: &Rc<Battery>, profiles: Rc<PowerProfiles>) {
    let level = Rc::new(Cell::new(Warning::None));
    let shown = Rc::new(RefCell::new(Shown::default()));
    // The two services load apart: update the button when the profile comes or changes.
    let (l, sh, p) = (level.clone(), shown.clone(), profiles.clone());
    profiles.active.subscribe(move |_| {
        if l.get() == Warning::Critical
            && let Some((notes, id)) = live(&sh.borrow())
        {
            notes.set_actions(id, saver_actions(&p));
        }
    });
    battery.state.subscribe(move |b| {
        let new = warning(b);
        if new == level.get() {
            return;
        }
        if let Some((notes, id)) = live(&shown.take()).filter(|(n, id)| n.list.get().iter().any(|x| x.id == *id)) {
            notes.close(id, crate::notifications::DISMISSED);
        }
        // The notification goes through the notifications module: none while it is off.
        let Some(notes) = crate::notifications::current() else { return };
        level.set(new);
        let percent = b.percent.round();
        let id = match new {
            Warning::None => return,
            Warning::Low => notes.post(
                false,
                "Battery",
                "battery-level-10-symbolic",
                "Battery Low",
                &format!("{percent:.0} % left. Plug in the charger."),
                &[],
                |_| {},
            ),
            Warning::Critical => {
                let actions = saver_actions(&profiles);
                let p = profiles.clone();
                notes.post(
                    true,
                    "Battery",
                    "battery-level-0-symbolic",
                    "Battery Critically Low",
                    &format!("{percent:.0} % left. Plug in the charger now."),
                    actions,
                    move |key| {
                        if key == "power-saver" {
                            p.set("power-saver");
                        }
                    },
                )
            }
        };
        shown.replace(Some((Rc::downgrade(&notes), id)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_only_on_battery_at_upower_levels() {
        let b = |warning_level, charging| BatteryState { present: true, percent: 9.0, charging, warning_level, ..Default::default() };
        assert_eq!(warning(&b(1, false)), Warning::None);
        assert_eq!(warning(&b(3, false)), Warning::Low);
        assert_eq!(warning(&b(4, false)), Warning::Critical);
        assert_eq!(warning(&b(5, false)), Warning::Critical);
        assert_eq!(warning(&b(4, true)), Warning::None);
        assert_eq!(warning(&BatteryState { present: false, ..b(3, false) }), Warning::None);
    }
}
