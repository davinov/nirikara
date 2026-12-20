//! Notification daemon: we own `org.freedesktop.Notifications`.
//! Spec: https://specifications.freedesktop.org/notification-spec/latest/

use gtk::gdk;
use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;
use nirikara_core::Observable;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.freedesktop.Notifications";
/// The list keeps the newest ones: images make old notifications heavy.
const MAX_KEPT: usize = 100;
const XML: &str = r#"<node><interface name="org.freedesktop.Notifications">
  <method name="GetCapabilities"><arg direction="out" type="as"/></method>
  <method name="Notify">
    <arg direction="in" type="s"/><arg direction="in" type="u"/><arg direction="in" type="s"/>
    <arg direction="in" type="s"/><arg direction="in" type="s"/><arg direction="in" type="as"/>
    <arg direction="in" type="a{sv}"/><arg direction="in" type="i"/><arg direction="out" type="u"/>
  </method>
  <method name="CloseNotification"><arg direction="in" type="u"/></method>
  <method name="GetServerInformation">
    <arg direction="out" type="s"/><arg direction="out" type="s"/><arg direction="out" type="s"/><arg direction="out" type="s"/>
  </method>
  <signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
  <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
  <signal name="NotificationReplied"><arg type="u"/><arg type="s"/></signal>
</interface></node>"#;

/// Close reasons from the spec.
pub const EXPIRED: u32 = 1;
pub const DISMISSED: u32 = 2;
const CLOSED_BY_CALL: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub app_icon: Option<gio::Icon>,
    /// Large picture, e.g. a contact photo.
    pub image: Option<gio::Icon>,
    pub summary: String,
    /// May hold simple markup (`<b>`, `<i>`, `<a>`).
    pub body: String,
    /// (key, label) pairs. The key "default" means a click on the notification.
    pub actions: Vec<(String, String)>,
    pub critical: bool,
    /// Milliseconds: `None` means use the shell default, `Some(0)` means never.
    pub timeout: Option<u32>,
    pub time: glib::DateTime,
}

/// Runs a button of the shell's own notification, given its key.
type Handler = Rc<dyn Fn(&str)>;

pub struct Notifications {
    /// Newest first.
    pub list: Rc<Observable<Vec<Notification>>>,
    /// The notification to show right now as a popup.
    pub popup: Rc<Observable<Option<Notification>>>,
    /// The id of the last closed notification, so its popup can go even when
    /// `popup` already holds a newer one.
    pub closed: Rc<Observable<u32>>,
    /// The last notification whose buttons changed, so its popup can change
    /// in place.
    pub changed: Rc<Observable<Option<Notification>>>,
    conn: RefCell<Option<gio::DBusConnection>>,
    /// The exported object, removed when the module stops.
    registration: RefCell<Option<gio::RegistrationId>>,
    next_id: Cell<u32>,
    /// Button handlers of the shell's own notifications, by id.
    own: RefCell<HashMap<u32, Handler>>,
    /// The app (bus name) that sent each notification with a reply field.
    /// The reply goes only to it: other apps must not read it.
    reply_to: RefCell<HashMap<u32, String>>,
    /// While true, new notifications go to the list without a popup.
    holding: Cell<bool>,
    /// The ids that came while holding, oldest first.
    held: RefCell<Vec<u32>>,
}

/// Turns an icon string (name, path or file:// URI) into an icon.
fn icon_from_str(s: &str) -> Option<gio::Icon> {
    if s.is_empty() {
        None
    } else if s.starts_with('/') || s.starts_with("file://") {
        let file = if s.starts_with('/') { gio::File::for_path(s) } else { gio::File::for_uri(s) };
        Some(gio::FileIcon::new(&file).upcast())
    } else {
        Some(gio::ThemedIcon::new(s).upcast())
    }
}

/// Only 8-bit RGB or RGBA, which is what the spec allows, with sizes that fit the data.
fn data_ok(w: i32, h: i32, stride: i32, alpha: bool, bits: i32, channels: i32, len: usize) -> bool {
    bits == 8 && channels == if alpha { 4 } else { 3 } && crate::pixels_fit(w, h, stride, channels, len)
}

/// Raw pixels from the `image-data` hint: (iiibiiay).
pub(crate) fn icon_from_data(v: &Variant) -> Option<gio::Icon> {
    let (w, h, stride, alpha, bits, channels, data) = v.get::<(i32, i32, i32, bool, i32, i32, Vec<u8>)>()?;
    let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    if !data_ok(w, h, stride, alpha, bits, channels, data.len()) {
        return None;
    }
    let tex = gdk::MemoryTexture::new(w, h, format, &glib::Bytes::from_owned(data), stride as usize);
    Some(tex.upcast())
}

impl Notifications {
    pub fn new() -> Rc<Self> {
        Self::with_bus(!nirikara_core::is_fake())
    }

    /// With `bus` false, the service stays off D-Bus (fake mode and tests).
    fn with_bus(bus: bool) -> Rc<Self> {
        let this = Rc::new(Self {
            list: Observable::new(Vec::new()),
            popup: Observable::new(None),
            conn: RefCell::new(None),
            registration: RefCell::new(None),
            next_id: Cell::new(1),
            own: RefCell::new(HashMap::new()),
            closed: Observable::new(0),
            changed: Observable::new(None),
            reply_to: RefCell::new(HashMap::new()),
            holding: Cell::new(false),
            held: RefCell::new(Vec::new()),
        });
        if !bus {
            return this;
        }
        let weak = Rc::downgrade(&this);
        let owner = gio::bus_own_name(
            gio::BusType::Session,
            IFACE,
            gio::BusNameOwnerFlags::REPLACE | gio::BusNameOwnerFlags::ALLOW_REPLACEMENT,
            move |conn, _| {
                let Some(this) = weak.upgrade() else { return };
                this.register(&conn);
            },
            |_, _| eprintln!("notifications: name acquired"),
            |_, _| eprintln!("notifications: another daemon owns {IFACE}"),
        );
        // When the module stops, another daemon (or our next start) can take the name.
        let weak = Rc::downgrade(&this);
        nirikara_core::on_drop(move || {
            if let Some(this) = weak.upgrade()
                && let (Some(conn), Some(id)) = (this.conn.borrow().as_ref(), this.registration.take())
            {
                let _ = conn.unregister_object(id);
            }
            gio::bus_unown_name(owner);
        });
        this
    }

    fn register(self: &Rc<Self>, conn: &gio::DBusConnection) {
        let info = gio::DBusNodeInfo::for_xml(XML).expect("valid XML");
        let iface = info.lookup_interface(IFACE).expect("interface in XML");
        let weak = Rc::downgrade(self);
        let res = conn
            .register_object(PATH, &iface)
            .method_call(move |_, sender, _, _, method, params, inv| {
                let Some(this) = weak.upgrade() else { return };
                let reply = match method {
                    "GetCapabilities" => Some(
                        (vec![
                            "body",
                            "body-markup",
                            "body-hyperlinks",
                            "actions",
                            "icon-static",
                            "persistence",
                            "inline-reply",
                        ],)
                            .to_variant(),
                    ),
                    "GetServerInformation" => {
                        Some(("nirikara", "nirikara", env!("CARGO_PKG_VERSION"), "1.2").to_variant())
                    }
                    "Notify" => this.notify(sender, &params).map(|id| (id,).to_variant()),
                    "CloseNotification" => {
                        if let Some((id,)) = params.get::<(u32,)>() {
                            this.close(id, CLOSED_BY_CALL);
                        }
                        Some(().to_variant())
                    }
                    _ => None,
                };
                match reply {
                    Some(v) => inv.return_value(Some(&v)),
                    None => inv.return_dbus_error("org.freedesktop.DBus.Error.InvalidArgs", "bad call"),
                }
            })
            .build();
        match res {
            Ok(id) => drop(self.registration.replace(Some(id))),
            Err(e) => eprintln!("notifications: {e}"),
        }
        self.conn.replace(Some(conn.clone()));
    }

    fn notify(&self, sender: Option<&str>, params: &Variant) -> Option<u32> {
        type Args = (String, u32, String, String, String, Vec<String>, HashMap<String, Variant>, i32);
        let (app_name, replaces, app_icon, summary, body, actions, hints, timeout) = params.get::<Args>()?;
        // Only the app that sent a notification with a reply field may replace it:
        // else another app could get the reply.
        let owner = self.reply_to.borrow().get(&replaces).cloned();
        let id = if replaces != 0
            && !self.own.borrow().contains_key(&replaces)
            && owner.is_none_or(|o| Some(o.as_str()) == sender)
            && self.list.get().iter().any(|n| n.id == replaces)
        {
            replaces
        } else {
            self.new_id()
        };
        let hint_str = |k: &str| hints.get(k).and_then(|v| v.get::<String>());
        let image = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|k| hints.get(*k).and_then(icon_from_data))
            .or_else(|| hint_str("image-path").or(hint_str("image_path")).and_then(|s| icon_from_str(&s)));
        // Fall back to the icon of the app's desktop file.
        let app_icon = icon_from_str(&app_icon).or_else(|| {
            let entry = hint_str("desktop-entry")?;
            let id = format!("{entry}.desktop");
            gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(id.as_str()))?.icon()
        });
        let n = Notification {
            id,
            app_name,
            app_icon,
            image,
            summary,
            body,
            actions: actions.as_chunks::<2>().0.iter().map(|[key, label]| (key.clone(), label.clone())).collect(),
            critical: hints.get("urgency").and_then(|v| v.get::<u8>()) == Some(2),
            timeout: u32::try_from(timeout).ok(),
            time: glib::DateTime::now_local().ok()?,
        };
        match sender.filter(|_| n.actions.iter().any(|(key, _)| key == "inline-reply")) {
            Some(sender) => self.reply_to.borrow_mut().insert(id, sender.into()),
            None => self.reply_to.borrow_mut().remove(&id),
        };
        let transient = hints.get("transient").and_then(|v| v.get::<bool>()).unwrap_or(false);
        self.add(n, transient);
        Some(id)
    }

    fn new_id(&self) -> u32 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    /// Shows a notification from the shell itself. A click on a button
    /// calls `on_action` with its key. A `critical` one stays until closed,
    /// even with Do Not Disturb. Returns the id, to close it later.
    #[allow(clippy::too_many_arguments)]
    pub fn post(
        &self,
        critical: bool,
        app_name: &str,
        icon: &str,
        summary: &str,
        body: &str,
        actions: &[(&str, &str)],
        on_action: impl Fn(&str) + 'static,
    ) -> u32 {
        let id = self.new_id();
        self.own.borrow_mut().insert(id, Rc::new(on_action));
        let n = Notification {
            id,
            app_name: app_name.into(),
            app_icon: icon_from_str(icon),
            image: None,
            summary: summary.into(),
            body: body.into(),
            actions: actions.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect(),
            critical,
            timeout: None,
            time: glib::DateTime::now_local().expect("local time"),
        };
        self.add(n, false);
        id
    }

    /// Changes the buttons of a notification, in place: it does not show
    /// again as a new popup.
    pub fn set_actions(&self, id: u32, actions: &[(&str, &str)]) {
        let actions: Vec<(String, String)> = actions.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect();
        let mut list = self.list.get();
        let Some(n) = list.iter_mut().find(|n| n.id == id) else { return };
        if n.actions == actions {
            return;
        }
        n.actions = actions;
        let n = n.clone();
        self.list.set(list);
        self.changed.set(Some(n));
    }

    /// Shows a notification, and keeps it in the list unless `transient`.
    /// The gallery calls it directly with fake notifications.
    pub fn add(&self, n: Notification, transient: bool) {
        if !transient {
            let mut list = self.list.get();
            list.retain(|old| old.id != n.id);
            list.insert(0, n.clone());
            for old in list.drain(MAX_KEPT.min(list.len())..) {
                self.own.borrow_mut().remove(&old.id);
                self.reply_to.borrow_mut().remove(&old.id);
            }
            self.list.set(list);
        }
        if self.holding.get() {
            // An update keeps the same id: hold it only once.
            let mut held = self.held.borrow_mut();
            if !transient && !held.contains(&n.id) {
                held.push(n.id);
            }
            return;
        }
        self.popup.set(Some(n));
    }

    /// Holds the popups (while the screen is shared), or lets them go again.
    /// Holding hides the popup on screen. On release, the one notification
    /// that came pops up, or a summary when several came.
    pub fn hold(&self, on: bool) {
        if self.holding.replace(on) == on {
            return;
        }
        if on {
            self.popup.set(None);
            return;
        }
        let ids = self.held.take();
        let list = self.list.get();
        // Oldest first, and only those still in the list.
        let held: Vec<Notification> = ids.iter().filter_map(|id| list.iter().find(|n| n.id == *id).cloned()).collect();
        match held.as_slice() {
            [] => {}
            [one] => self.popup.set(Some(one.clone())),
            _ => {
                let (summary, body) = held_summary(&held);
                let n = Notification {
                    id: self.new_id(),
                    app_name: "Notifications".into(),
                    app_icon: icon_from_str("preferences-system-notifications-symbolic"),
                    image: None,
                    summary,
                    body,
                    actions: Vec::new(),
                    critical: false,
                    timeout: None,
                    time: glib::DateTime::now_local().expect("local time"),
                };
                self.popup.set(Some(n));
            }
        }
    }

    /// Sends a signal to `to`, or to every app with `None`.
    fn emit(&self, to: Option<&str>, signal: &str, args: Variant) {
        if let Some(conn) = self.conn.borrow().as_ref() {
            let _ = conn.emit_signal(to, PATH, IFACE, signal, Some(&args));
        }
    }

    /// Removes a notification and tells the app why.
    pub fn close(&self, id: u32, reason: u32) {
        self.own.borrow_mut().remove(&id);
        self.reply_to.borrow_mut().remove(&id);
        let mut list = self.list.get();
        list.retain(|n| n.id != id);
        self.list.set(list);
        if self.popup.get().is_some_and(|n| n.id == id) {
            self.popup.set(None);
        }
        self.closed.set(id);
        self.emit(None, "NotificationClosed", (id, reason).to_variant());
    }

    /// Runs an action, then dismisses the notification.
    pub fn invoke(&self, id: u32, action: &str) {
        let own = self.own.borrow().get(&id).cloned();
        match own {
            Some(f) => f(action),
            None => self.emit(None, "ActionInvoked", (id, action).to_variant()),
        }
        self.close(id, DISMISSED);
    }

    /// Sends a reply typed in the card, then dismisses the notification.
    pub fn reply(&self, id: u32, text: &str) {
        let to = self.reply_to.borrow().get(&id).cloned();
        if let Some(to) = to {
            self.emit(Some(&to), "NotificationReplied", (id, text).to_variant());
        }
        self.close(id, DISMISSED);
    }

    pub fn clear(&self) {
        for n in self.list.get() {
            self.close(n.id, DISMISSED);
        }
    }
}

/// The title and body of the popup for notifications held during a screen share.
fn held_summary(held: &[Notification]) -> (String, String) {
    let mut apps: Vec<&str> = Vec::new();
    for n in held {
        if !apps.contains(&n.app_name.as_str()) {
            apps.push(&n.app_name);
        }
    }
    (format!("{} new notifications", held.len()), format!("From {}, while the screen was shared", apps.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_data_checks() {
        assert!(data_ok(2, 2, 6, false, 8, 3, 12));
        assert!(data_ok(2, 2, 8, true, 8, 4, 16));
        // Channels must match alpha, and only 8 bits.
        assert!(!data_ok(2, 2, 8, false, 8, 4, 16));
        assert!(!data_ok(2, 2, 12, true, 16, 4, 24));
        // The crash from the review: (100, 1, 1, false, 8, 3, []).
        assert!(!data_ok(100, 1, 1, false, 8, 3, 0));
        let bad = (100i32, 1i32, 1i32, false, 8i32, 3i32, Vec::<u8>::new()).to_variant();
        assert!(icon_from_data(&bad).is_none());
    }

    /// A service with no D-Bus.
    fn service() -> Rc<Notifications> {
        Notifications::with_bus(false)
    }

    /// The `Notify` call of an app.
    fn call(replaces: u32, actions: &[&str], hints: &[(&str, Variant)], timeout: i32) -> Variant {
        let actions: Vec<String> = actions.iter().map(|s| s.to_string()).collect();
        let hints: HashMap<String, Variant> = hints.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        ("Mail".to_string(), replaces, String::new(), "Dana".to_string(), "Hi".to_string(), actions, hints, timeout)
            .to_variant()
    }

    #[test]
    fn notify_reads_actions_urgency_and_timeout() {
        let svc = service();
        let id = svc.notify(None, &call(0, &["default", "Open", "later", "Later"], &[("urgency", 2u8.to_variant())], -1)).unwrap();
        let n = &svc.list.get()[0];
        assert_eq!(n.id, id);
        assert_eq!(n.actions, [("default".into(), "Open".into()), ("later".into(), "Later".into())]);
        assert!(n.critical);
        assert_eq!(n.timeout, None);
        assert_eq!(n.app_icon, None);
        svc.notify(None, &call(0, &["odd"], &[("urgency", 1u8.to_variant())], 0)).unwrap();
        let n = &svc.list.get()[0];
        assert!(n.actions.is_empty(), "an action with no label is dropped");
        assert!(!n.critical);
        assert_eq!(n.timeout, Some(0));
    }

    #[test]
    fn replaces_only_a_known_notification() {
        let svc = service();
        let id = svc.notify(None, &call(0, &[], &[], -1)).unwrap();
        assert_eq!(svc.notify(None, &call(id, &[], &[], -1)), Some(id));
        assert_eq!(svc.list.get().len(), 1);
        // An unknown id gets a new one.
        assert_ne!(svc.notify(None, &call(999, &[], &[], -1)), Some(999));
        // An app cannot replace the shell's own notification.
        let own = svc.post(false, "Shell", "", "Update", "", &[], |_| {});
        assert_ne!(svc.notify(None, &call(own, &[], &[], -1)), Some(own));
    }

    #[test]
    fn only_the_sender_replaces_a_reply_notification() {
        let svc = service();
        let id = svc.notify(Some(":1.1"), &call(0, &["inline-reply", "Reply"], &[], -1)).unwrap();
        assert_ne!(svc.notify(Some(":1.2"), &call(id, &[], &[], -1)), Some(id));
        assert_eq!(svc.notify(Some(":1.1"), &call(id, &[], &[], -1)), Some(id));
        // The new version has no reply field: any app may replace it now.
        assert_eq!(svc.notify(Some(":1.2"), &call(id, &[], &[], -1)), Some(id));
    }

    #[test]
    fn transient_shows_but_is_not_kept() {
        let svc = service();
        let id = svc.notify(None, &call(0, &[], &[("transient", true.to_variant())], -1)).unwrap();
        assert!(svc.list.get().is_empty());
        assert_eq!(svc.popup.get().map(|n| n.id), Some(id));
    }

    #[test]
    fn list_keeps_the_newest() {
        let svc = service();
        for _ in 0..MAX_KEPT + 5 {
            svc.notify(None, &call(0, &[], &[], -1));
        }
        let list = svc.list.get();
        assert_eq!(list.len(), MAX_KEPT);
        assert_eq!(list[0].id, MAX_KEPT as u32 + 5);
    }

    #[test]
    fn close_removes_and_hides_the_popup() {
        let svc = service();
        let id = svc.notify(None, &call(0, &[], &[], -1)).unwrap();
        svc.close(id, DISMISSED);
        assert!(svc.list.get().is_empty());
        assert!(svc.popup.get().is_none());
        assert_eq!(svc.closed.get(), id);
    }

    #[test]
    fn invoke_runs_the_shell_handler() {
        let svc = service();
        let got = Rc::new(RefCell::new(String::new()));
        let g = got.clone();
        let id = svc.post(false, "Shell", "", "Update", "", &[("now", "Now")], move |k| *g.borrow_mut() = k.into());
        svc.invoke(id, "now");
        assert_eq!(got.borrow().as_str(), "now");
        assert!(svc.list.get().is_empty());
    }

    #[test]
    fn set_actions_changes_the_buttons_in_place() {
        let svc = service();
        let id = svc.post(true, "Battery", "", "Low", "", &[], |_| {});
        let other = svc.post(false, "Shell", "", "Other", "", &[], |_| {});
        svc.set_actions(id, &[("power-saver", "Power Saver")]);
        let list = svc.list.get();
        assert_eq!(list.iter().map(|n| n.id).collect::<Vec<_>>(), [other, id]);
        assert_eq!(list[1].actions, [("power-saver".to_string(), "Power Saver".to_string())]);
        assert_eq!(svc.popup.get().map(|n| n.id), Some(other));
        assert_eq!(svc.changed.get().map(|n| n.id), Some(id));
    }

    #[test]
    fn icon_strings() {
        assert!(icon_from_str("").is_none());
        let name = icon_from_str("mail-unread").unwrap();
        assert!(name.is::<gio::ThemedIcon>());
        assert!(icon_from_str("/tmp/a.png").unwrap().is::<gio::FileIcon>());
        assert!(icon_from_str("file:///tmp/a.png").unwrap().is::<gio::FileIcon>());
    }

    #[test]
    fn image_data_needs_enough_pixels() {
        let data = |w: i32, h: i32, stride: i32, len: usize| (w, h, stride, false, 8, 3, vec![0u8; len]).to_variant();
        assert!(icon_from_data(&data(2, 2, 6, 12)).is_some());
        assert!(icon_from_data(&data(2, 2, 6, 5)).is_none());
        assert!(icon_from_data(&data(0, 2, 6, 12)).is_none());
        assert!(icon_from_data(&"no".to_variant()).is_none());
    }

    #[test]
    fn hold_keeps_popups_until_release() {
        let svc = service();
        let first = svc.notify(None, &call(0, &[], &[], -1)).unwrap();
        svc.hold(true);
        assert!(svc.popup.get().is_none(), "holding hides the popup on screen");
        let id = svc.notify(None, &call(0, &[], &[("urgency", 2u8.to_variant())], -1)).unwrap();
        assert!(svc.popup.get().is_none(), "critical ones wait too");
        // Updates keep the same id: still one held notification.
        svc.notify(None, &call(id, &[], &[], -1));
        svc.notify(None, &call(id, &[], &[], -1));
        assert_eq!(svc.list.get().len(), 2);
        svc.hold(false);
        assert_eq!(svc.popup.get().map(|n| n.id), Some(id), "one notification pops up itself");
        assert_ne!(id, first);
    }

    #[test]
    fn release_sums_up_several() {
        let svc = service();
        svc.hold(true);
        let gone = svc.notify(None, &call(0, &[], &[], -1)).unwrap();
        svc.notify(None, &call(0, &[], &[], -1));
        svc.notify(None, &call(0, &[], &[], -1));
        svc.notify(None, &call(0, &[], &[("transient", true.to_variant())], -1));
        svc.close(gone, DISMISSED);
        svc.hold(false);
        let n = svc.popup.get().unwrap();
        assert_eq!(n.summary, "2 new notifications");
        assert_eq!(n.body, "From Mail, while the screen was shared");
        assert_eq!(svc.list.get().len(), 2, "the summary is not kept");
        // Nothing held: no popup.
        svc.popup.set(None);
        svc.hold(true);
        svc.hold(false);
        assert!(svc.popup.get().is_none());
    }
}
