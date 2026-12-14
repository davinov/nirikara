//! Calendars from Evolution Data Server, over D-Bus. GNOME Online Accounts
//! calendars come through it too.

use super::ics::{self, Event};
use gtk::gio;
use gtk::glib::{DateTime, KeyFile, Variant, VariantDict};
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

const IFACE: &str = "org.gnome.evolution.dataserver.Calendar";

const SOURCES: &str = "org.gnome.evolution.dataserver.Sources5";

pub struct Events {
    /// By source uid. `None` while it opens.
    calendars: RefCell<Vec<(String, Option<gio::DBusProxy>)>>,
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
                SOURCES,
                "/org/gnome/evolution/dataserver/SourceManager",
                "org.freedesktop.DBus.ObjectManager",
            )
            .await
            else {
                return;
            };
            sync(&weak, &sources).await;
            // A calendar added, removed, turned on or off: read the list again.
            let (w, s) = (weak.clone(), sources.clone());
            let flags = gio::DBusSignalFlags::NONE;
            let sub =
                sources.connection().subscribe_to_signal(Some(SOURCES), None, None, None, None, flags, move |_| {
                    let (w, s) = (w.clone(), s.clone());
                    nirikara_core::spawn(async move { sync(&w, &s).await });
                });
            nirikara_core::on_drop(move || drop(sub));
        });
        this
    }

    fn bump(&self) {
        self.changed.update(self.changed.get() + 1);
    }

    /// Every event that overlaps `[from, to)`, sorted by start.
    pub async fn fetch(&self, from: &DateTime, to: &DateTime) -> Vec<Event> {
        let mut out: Vec<Event> = self.fake.borrow().clone();
        let utc = |d: &DateTime| d.to_utc().unwrap().format("%Y%m%dT%H%M%SZ").unwrap();
        let query = format!(r#"(occur-in-time-range? (make-time "{}") (make-time "{}"))"#, utc(from), utc(to));
        let calendars: Vec<_> = self.calendars.borrow().iter().filter_map(|c| c.1.clone()).collect();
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

/// Opens the calendars that are new, and drops those removed or turned off.
async fn sync(weak: &Weak<Events>, sources: &gio::DBusProxy) {
    let Ok(objects) = sources.call_future("GetManagedObjects", None, gio::DBusCallFlags::NONE, -1).await else {
        return;
    };
    let Some(this) = weak.upgrade() else { return };
    let uids = calendar_uids(&objects.child_value(0));
    let mut cals = this.calendars.borrow_mut();
    let before = cals.len();
    cals.retain(|(uid, _)| uids.contains(uid));
    if cals.len() != before {
        drop(cals);
        this.bump();
        cals = this.calendars.borrow_mut();
    }
    let new: Vec<String> = uids.into_iter().filter(|u| !cals.iter().any(|c| c.0 == *u)).collect();
    for uid in new {
        cals.push((uid.clone(), None));
        let weak = weak.clone();
        nirikara_core::spawn(async move {
            let opened = open(&uid).await;
            let Some(this) = weak.upgrade() else { return };
            let mut cals = this.calendars.borrow_mut();
            // Removed while it opened.
            let Some(i) = cals.iter().position(|c| c.0 == uid) else { return };
            match opened {
                Ok(cal) => {
                    // The Revision property changes with the calendar's content.
                    let changed = this.changed.clone();
                    dbus::on_props_changed(&cal, move |_| changed.update(changed.get() + 1));
                    cals[i].1 = Some(cal);
                    drop(cals);
                    this.bump();
                }
                Err(e) => {
                    // The next sync tries again.
                    cals.remove(i);
                    eprintln!("events: calendar {uid}: {e}");
                }
            }
        });
    }
}

/// The calendars that are on, from the source manager's objects.
fn calendar_uids(objects: &Variant) -> Vec<String> {
    // Each entry: (path, {interface: {property: value}}). Only the inner level is an a{sv}.
    let source = |entry: Variant| {
        let ifaces = entry.child_value(1);
        ifaces.iter().find(|i| i.child_value(0).str() == Some("org.gnome.evolution.dataserver.Source")).map(|i| i.child_value(1))
    };
    objects
        .iter()
        .filter_map(source)
        .map(|v| VariantDict::new(Some(&v)))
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

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_calendars_that_are_on() {
        // GVariant text: one object per calendar, with a second interface around the Source one.
        let source = |uid: &str, data: &str| {
            let props = format!("{{'UID': <'{uid}'>, 'Data': <'{data}'>}}");
            format!("objectpath '/{uid}': {{'org.gnome.evolution.dataserver.Source': {props}, 'org.freedesktop.DBus.Peer': @a{{sv}} {{}}}}")
        };
        let text = format!(
            "{{{}, {}, {}}}",
            source("on", "[Data Source]\\nEnabled=true\\n[Calendar]\\nSelected=true\\n"),
            source("off", "[Data Source]\\nEnabled=false\\n[Calendar]\\n"),
            source("book", "[Data Source]\\nEnabled=true\\n[Address Book]\\n"),
        );
        let objects = gtk::glib::Variant::parse(None, &text).unwrap();
        assert_eq!(super::calendar_uids(&objects), ["on"]);
    }
}
