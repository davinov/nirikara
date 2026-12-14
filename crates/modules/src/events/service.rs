//! Calendars from Evolution Data Server, over D-Bus. GNOME Online Accounts
//! calendars come through it too.

use super::ics::{self, Event};
use gtk::gio;
use gtk::glib::{DateTime, KeyFile, Variant, VariantDict};
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::rc::Rc;

const IFACE: &str = "org.gnome.evolution.dataserver.Calendar";

pub struct Events {
    calendars: RefCell<Vec<gio::DBusProxy>>,
    /// Goes up when a calendar changes: the pages fetch again.
    pub changed: Rc<Observable<u32>>,
    /// Gallery only: shown in place of the real calendars.
    pub fake: RefCell<Vec<Event>>,
}

impl Events {
    pub fn new() -> Rc<Self> {
        let this =
            Rc::new(Self { calendars: RefCell::default(), changed: Observable::new(0), fake: RefCell::default() });
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            // No EDS: no calendars, and nothing to log.
            let Ok(sources) = dbus::proxy(
                gio::BusType::Session,
                "org.gnome.evolution.dataserver.Sources5",
                "/org/gnome/evolution/dataserver/SourceManager",
                "org.freedesktop.DBus.ObjectManager",
            )
            .await
            else {
                return;
            };
            let Ok(objects) = sources.call_future("GetManagedObjects", None, gio::DBusCallFlags::NONE, -1).await else {
                return;
            };
            // shortcut: sources are read once; a calendar added later shows after a restart.
            for uid in calendar_uids(&objects.child_value(0)) {
                let weak = weak.clone();
                nirikara_core::spawn(async move {
                    match open(&uid).await {
                        Ok(cal) => {
                            let Some(this) = weak.upgrade() else { return };
                            // The Revision property changes with the calendar's content.
                            let changed = this.changed.clone();
                            dbus::on_props_changed(&cal, move |_| changed.update(changed.get() + 1));
                            this.calendars.borrow_mut().push(cal);
                            this.changed.update(this.changed.get() + 1);
                        }
                        Err(e) => eprintln!("events: calendar {uid}: {e}"),
                    }
                });
            }
        });
        this
    }

    /// Every event that overlaps `[from, to)`, sorted by start.
    pub async fn fetch(&self, from: &DateTime, to: &DateTime) -> Vec<Event> {
        let mut out: Vec<Event> = self.fake.borrow().clone();
        let utc = |d: &DateTime| d.to_utc().unwrap().format("%Y%m%dT%H%M%SZ").unwrap();
        let query = format!(r#"(occur-in-time-range? (make-time "{}") (make-time "{}"))"#, utc(from), utc(to));
        let calendars = self.calendars.borrow().clone();
        for cal in calendars {
            let reply = cal.call_future("GetObjectList", Some(&(&query,).to_variant()), gio::DBusCallFlags::NONE, -1);
            match reply.await.map(|r| r.get::<(Vec<String>,)>()) {
                Ok(Some((objects,))) => out.extend(ics::events(&objects, from, to)),
                Ok(None) => {}
                Err(e) => eprintln!("events: {e}"),
            }
        }
        out.retain(|e| e.start < *to && (e.end > *from || e.start >= *from));
        out.sort_by(|a, b| (!a.all_day, &a.start).cmp(&(!b.all_day, &b.start)));
        out
    }
}

/// The calendars that are on, from the source manager's objects.
fn calendar_uids(objects: &Variant) -> Vec<String> {
    let dict = |v: Variant| VariantDict::new(Some(&v));
    let source =
        |entry: Variant| dict(entry.child_value(1)).lookup_value("org.gnome.evolution.dataserver.Source", None);
    objects
        .iter()
        .filter_map(source)
        .map(dict)
        .filter_map(|s| {
            let uid = s.lookup_value("UID", None)?.get::<String>()?;
            let data = s.lookup_value("Data", None)?.get::<String>()?;
            let file = KeyFile::new();
            file.load_from_data(&data, gtk::glib::KeyFileFlags::NONE).ok()?;
            let off = |group: &str, key: &str| file.boolean(group, key).is_ok_and(|on| !on);
            (file.has_group("Calendar") && !off("Data Source", "Enabled") && !off("Calendar", "Selected"))
                .then_some(uid)
        })
        .collect()
}

/// Opens one calendar: the factory gives the object that serves it.
async fn open(uid: &str) -> Result<gio::DBusProxy, gtk::glib::Error> {
    let factory = dbus::proxy(
        gio::BusType::Session,
        "org.gnome.evolution.dataserver.Calendar8",
        "/org/gnome/evolution/dataserver/CalendarFactory",
        "org.gnome.evolution.dataserver.CalendarFactory",
    )
    .await?;
    let reply = factory.call_future("OpenCalendar", Some(&(uid,).to_variant()), gio::DBusCallFlags::NONE, -1).await?;
    let (path, name) = reply.get::<(String, String)>().unwrap_or_default();
    let cal = dbus::proxy(gio::BusType::Session, &name, &path, IFACE).await?;
    cal.call_future("Open", None, gio::DBusCallFlags::NONE, -1).await?;
    Ok(cal)
}
