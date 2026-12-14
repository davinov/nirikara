//! Removable drives through UDisks2: the filesystems of USB drives and SD cards.

use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const UDISKS: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const LOOP: &str = "org.freedesktop.UDisks2.Loop";

/// A filesystem on a removable drive.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    /// Object path of the block device that holds the filesystem.
    pub block: String,
    /// Object path of its drive, to power it off.
    pub drive: String,
    pub name: String,
    pub mount: Option<String>,
}

pub struct Drives {
    pub list: Rc<Observable<Vec<Drive>>>,
    /// A drive that was just plugged in. Not set for drives already there at start.
    pub plugged: Rc<Observable<Option<Drive>>>,
    manager: RefCell<Option<gio::DBusObjectManager>>,
}

/// UDisks gives mount points as NUL-terminated byte strings.
fn mount_point(points: Vec<Vec<u8>>) -> Option<String> {
    let p = points.into_iter().next()?;
    Some(String::from_utf8_lossy(p.strip_suffix(&[0]).unwrap_or(&p)).into_owned())
}

fn proxy(m: &gio::DBusObjectManager, path: &str, iface: &str) -> Option<gio::DBusProxy> {
    gio::prelude::DBusObjectManagerExt::interface(m, path, iface)?.downcast().ok()
}

/// The filesystems on removable, user-facing drives. Skips system, hidden and loop devices.
fn scan(m: &gio::DBusObjectManager) -> Vec<Drive> {
    let mut list = Vec::new();
    for obj in m.objects() {
        let path = obj.object_path();
        let (Some(block), Some(fs)) = (proxy(m, &path, BLOCK), proxy(m, &path, FILESYSTEM)) else { continue };
        if gio::prelude::DBusObjectExt::interface(&obj, LOOP).is_some()
            || dbus::prop(&block, "HintIgnore").unwrap_or(false)
            || dbus::prop(&block, "HintSystem").unwrap_or(true)
        {
            continue;
        }
        let drive_path: String =
            dbus::prop::<glib::variant::ObjectPath>(&block, "Drive").map(|p| p.to_string()).unwrap_or_default();
        let Some(drive) = proxy(m, &drive_path, DRIVE) else { continue };
        if !dbus::prop(&drive, "Removable").unwrap_or(false) && !dbus::prop(&drive, "MediaRemovable").unwrap_or(false) {
            continue;
        }
        let label: String = dbus::prop(&block, "IdLabel").unwrap_or_default();
        let model: String = dbus::prop(&drive, "Model").unwrap_or_default();
        let name = [label, model].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| "Drive".into());
        let mount = dbus::prop(&fs, "MountPoints").and_then(mount_point);
        list.push(Drive { block: path.to_string(), drive: drive_path, name, mount });
    }
    list.sort_by(|a, b| a.block.cmp(&b.block));
    list
}

async fn call(m: &gio::DBusObjectManager, path: &str, iface: &str, method: &str) -> Result<Variant, glib::Error> {
    let p = proxy(m, path, iface).ok_or_else(|| glib::Error::new(gio::IOErrorEnum::NotFound, path))?;
    let no_options = (HashMap::<String, Variant>::new(),).to_variant();
    p.call_future(method, Some(&no_options), gio::DBusCallFlags::NONE, -1).await
}

impl Drives {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self {
            list: Observable::new(Vec::new()),
            plugged: Observable::new(None),
            manager: RefCell::new(None),
        });
        if nirikara_core::is_fake() {
            return this;
        }
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            let m = gio::DBusObjectManagerClient::new_for_bus_future(
                gio::BusType::System,
                gio::DBusObjectManagerClientFlags::NONE,
                UDISKS,
                "/org/freedesktop/UDisks2",
            )
            .await;
            let m: gio::DBusObjectManager = match m {
                Ok(m) => m.upcast(),
                Err(e) => return eprintln!("drives: {e}"),
            };
            let Some(this) = weak.upgrade() else { return };
            this.list.set(scan(&m));
            let weak = Rc::downgrade(&this);
            let refresh = move |m: &gio::DBusObjectManager| {
                let Some(this) = weak.upgrade() else { return };
                let old = this.list.get();
                let new = scan(m);
                for d in new.iter().filter(|d| !old.iter().any(|o| o.block == d.block)) {
                    this.plugged.set(Some(d.clone()));
                }
                this.list.update(new);
            };
            let mut ids = Vec::new();
            for signal in [
                "object-added",
                "object-removed",
                "interface-added",
                "interface-removed",
                "interface-proxy-properties-changed",
            ] {
                let r = refresh.clone();
                ids.push(m.connect_local(signal, false, move |args| {
                    r(&args[0].get().expect("the sender is the manager"));
                    None
                }));
            }
            let w = m.downgrade();
            nirikara_core::on_drop(move || {
                if let Some(m) = w.upgrade() {
                    ids.into_iter().for_each(|id| m.disconnect(id));
                }
            });
            this.manager.replace(Some(m));
        });
        this
    }

    /// Mounts the drive if needed, then opens it in the file manager.
    pub fn open(&self, d: &Drive) {
        let Some(m) = self.manager.borrow().clone() else {
            return eprintln!("fake mode: {} not opened", d.name);
        };
        let d = d.clone();
        nirikara_core::spawn(async move {
            let mount = match d.mount {
                Some(p) => p,
                None => match call(&m, &d.block, FILESYSTEM, "Mount").await.map(|v| v.get::<(String,)>()) {
                    Ok(Some((p,))) => p,
                    Ok(None) => return,
                    Err(e) => return eprintln!("drives: mount {}: {e}", d.name),
                },
            };
            match gio::AppInfo::default_for_type("inode/directory", false) {
                Some(app) => nirikara_plugin::launch::files(&app, &[gio::File::for_path(mount)]),
                None => eprintln!("drives: no file manager"),
            }
        });
    }

    /// Unmounts every filesystem of the drive, then powers it off.
    pub fn eject(&self, d: &Drive) {
        let Some(m) = self.manager.borrow().clone() else {
            // Fake mode: the drive goes away, as after a power off.
            let list = self.list.get().into_iter().filter(|x| x.drive != d.drive).collect();
            return self.list.update(list);
        };
        let parts: Vec<Drive> = self.list.get().into_iter().filter(|x| x.drive == d.drive).collect();
        let drive = d.drive.clone();
        nirikara_core::spawn(async move {
            for p in parts.iter().filter(|p| p.mount.is_some()) {
                if let Err(e) = call(&m, &p.block, FILESYSTEM, "Unmount").await {
                    // Still in use: keep it mounted, do not power off.
                    return eprintln!("drives: unmount {}: {e}", p.name);
                }
            }
            let can = proxy(&m, &drive, DRIVE).and_then(|p| dbus::prop(&p, "CanPowerOff")).unwrap_or(false);
            if can && let Err(e) = call(&m, &drive, DRIVE, "PowerOff").await {
                eprintln!("drives: power off: {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::mount_point;

    #[test]
    fn mount_points_drop_the_nul() {
        assert_eq!(mount_point(vec![b"/run/media/me/USB\0".to_vec()]).as_deref(), Some("/run/media/me/USB"));
        assert_eq!(mount_point(vec![]), None);
    }
}
