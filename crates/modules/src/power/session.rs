//! Power actions through logind. Lock and log out are in the shell,
//! because they depend on the config and on niri.

use gtk::glib::Variant;
use gtk::prelude::*;
use gtk::{gio, glib};

const NAME: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const IFACE: &str = "org.freedesktop.login1.Manager";

async fn call(method: &str, args: Variant) -> Result<Variant, glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::System).await?;
    // Let polkit ask for a password if needed.
    bus.call_future(Some(NAME), PATH, IFACE, method, Some(&args), None, gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, -1).await
}

fn logind(method: &'static str) {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: {method} skipped");
    }
    nirikara_core::spawn(async move {
        // interactive: let polkit ask if needed
        if let Err(e) = call(method, (true,).to_variant()).await {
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

pub fn hibernate() {
    logind("Hibernate");
}

/// What logind supports, besides the actions every system has:
/// hibernate, and where the system can restart to, besides the normal boot.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Targets {
    /// Needs swap and a resume setup, so most systems do not have it.
    pub hibernate: bool,
    pub firmware: bool,
    /// Boot loader entry ids, like `auto-windows` or `arch.conf`.
    pub entries: Vec<String>,
}

impl Targets {
    /// The system has somewhere else to restart to.
    pub fn any(&self) -> bool {
        self.firmware || !self.entries.is_empty()
    }
}

/// Gallery: the firmware setup and two other systems.
pub fn fake_targets(entries: bool, hibernate: bool) -> Targets {
    let entries = if entries { vec!["arch.conf".into(), "auto-windows".into(), "auto-efi-shell".into()] } else { vec![] };
    Targets { hibernate, firmware: true, entries }
}

/// Asks logind what the system supports. "challenge" means polkit will ask.
pub async fn targets() -> Targets {
    let Ok(proxy) = nirikara_core::dbus::proxy(gio::BusType::System, NAME, PATH, IFACE).await else { return Targets::default() };
    let ask = async |method: &str| match proxy.call_future(method, None, gio::DBusCallFlags::NONE, -1).await {
        Ok(v) => v.get::<(String,)>().map(|(s,)| s),
        Err(e) => {
            eprintln!("{method}: {e}");
            None
        }
    };
    // For these, only "na" and errors mean no.
    let can = async |method: &str| ask(method).await.is_some_and(|s| s != "na");
    // Hibernate also says "no" when there is no swap or resume setup.
    let hibernate = ask("CanHibernate").await.is_some_and(|s| s == "yes" || s == "challenge");
    let firmware = can("CanRebootToFirmwareSetup").await;
    let mut entries = Vec::new();
    if can("CanRebootToBootLoaderEntry").await {
        entries = nirikara_core::dbus::prop::<Vec<String>>(&proxy, "BootLoaderEntries").unwrap_or_default();
        entries.retain(|id| entry_name(id).is_some());
    }
    Targets { hibernate, firmware, entries }
}

/// A name a user knows for a boot entry id. None for the entries that are not
/// a system (reboot, power off, firmware: the firmware has its own row).
pub fn entry_name(id: &str) -> Option<String> {
    let known = match id {
        "auto-windows" => Some("Windows"),
        "auto-osx" => Some("macOS"),
        "auto-efi-shell" => Some("EFI Shell"),
        "auto-efi-default" => Some("EFI Default Loader"),
        "auto-reboot-to-firmware-setup" | "auto-reboot" | "auto-poweroff" => return None,
        _ => None,
    };
    if let Some(name) = known {
        return Some(name.into());
    }
    let base = id.strip_suffix(".conf").or_else(|| id.strip_suffix(".efi")).unwrap_or(id);
    let base = base.strip_prefix("auto-").unwrap_or(base);
    let words = base.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// Restarts to a boot entry, or to the firmware setup when `entry` is None.
pub fn reboot_to(entry: Option<String>) {
    if nirikara_core::is_fake() {
        return eprintln!("fake mode: restart to {} skipped", entry.as_deref().unwrap_or("firmware"));
    }
    let (set, clear) = match &entry {
        Some(id) => (("SetRebootToBootLoaderEntry", id.to_variant()), ("SetRebootToBootLoaderEntry", "".to_variant())),
        None => (("SetRebootToFirmwareSetup", true.to_variant()), ("SetRebootToFirmwareSetup", false.to_variant())),
    };
    nirikara_core::spawn(async move {
        if let Err(e) = call(set.0, Variant::tuple_from_iter([set.1])).await {
            return eprintln!("{}: {e}", set.0);
        }
        if let Err(e) = call("Reboot", (true,).to_variant()).await {
            eprintln!("Reboot: {e}");
            // The flag stays set in logind: clear it, so the next restart is a normal one.
            if let Err(e) = call(clear.0, Variant::tuple_from_iter([clear.1])).await {
                eprintln!("{}: {e}", clear.0);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::entry_name;

    #[test]
    fn names() {
        assert_eq!(entry_name("auto-windows").as_deref(), Some("Windows"));
        assert_eq!(entry_name("arch.conf").as_deref(), Some("Arch"));
        assert_eq!(entry_name("arch-linux-lts.efi").as_deref(), Some("Arch linux lts"));
        assert_eq!(entry_name("auto-reboot-to-firmware-setup"), None);
        assert_eq!(entry_name(".conf"), None);
    }
}
