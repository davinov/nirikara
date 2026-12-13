//! A nirikara plugin: the phone paired with KDE Connect (`kdeconnectd`).
//! - Status icon: the phone's battery, while the phone is reachable. A click
//!   opens the phone page.
//! - Island page: battery and signal, actions (ring, send the clipboard, browse
//!   files), and a button that opens the KDE Connect app.
//!
//! Both read one shared [`Phone`] state, which follows the daemon over D-Bus.
//! In the gallery, nothing talks to the daemon: knobs set a fake phone.

use gtk::glib::{self, subclass::prelude::*};
use gtk::{gio, prelude::*};
use adw::prelude::*;
use nirikara_plugin::{Extension, Point, implement, is_gallery};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::{Rc, Weak};

const BUS: &str = "org.kde.kdeconnect";
const ROOT: &str = "/modules/kdeconnect";
/// The page's app action: the plugin's module id (see the plugin API).
const PAGE: &str = "plugin.kdeconnect";
/// The KDE Connect app, for everything the page does not show.
const APP: &str = "org.kde.kdeconnect.app.desktop";

/// The first paired, reachable phone. Empty `id` when there is none.
#[derive(Clone, Default, PartialEq)]
struct State {
    id: String,
    name: String,
    /// -1 when the phone does not report it.
    charge: i32,
    charging: bool,
    /// Mobile network ("4G"), and its strength 0 to 4; -1 when unknown.
    network: String,
    signal: i32,
    /// The device's plugins that are on: the page enables its actions from them.
    plugins: Vec<String>,
}

/// The page's actions: (label, icon, KDE Connect plugin, D-Bus object, interface, method).
const ACTIONS: [(&str, &str, &str, &str, &str, &str); 3] = [
    ("Ring", "find-location-symbolic", "kdeconnect_findmyphone", "findmyphone", "org.kde.kdeconnect.device.findmyphone", "ring"),
    (
        "Send Clipboard",
        "edit-paste-symbolic",
        "kdeconnect_clipboard",
        "clipboard",
        "org.kde.kdeconnect.device.clipboard",
        "sendClipboard",
    ),
    ("Browse Files", "folder-symbolic", "kdeconnect_sftp", "sftp", "org.kde.kdeconnect.device.sftp", "startBrowsing"),
];

type Watcher = Box<dyn Fn(&State)>;

/// Follows the daemon while a status icon or tile exists.
struct Phone {
    state: RefCell<State>,
    watchers: RefCell<Vec<Watcher>>,
    conn: Option<gio::DBusConnection>,
    subs: RefCell<Vec<gio::SignalSubscription>>,
}

thread_local! {
    static PHONE: RefCell<Weak<Phone>> = RefCell::default();
}

impl Phone {
    /// The shared state: made by the first user, gone with the last one.
    fn get() -> Rc<Phone> {
        if let Some(p) = PHONE.with(|p| p.borrow().upgrade()) {
            return p;
        }
        let gallery = is_gallery();
        let conn = if gallery { None } else { gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok() };
        let phone = Rc::new(Phone {
            state: RefCell::new(if gallery { gallery_phone(true, 64, false) } else { State::default() }),
            watchers: RefCell::default(),
            conn,
            subs: RefCell::default(),
        });
        PHONE.with(|p| p.replace(Rc::downgrade(&phone)));
        if let Some(conn) = &phone.conn {
            // Any change in the daemon (devices, reachability, battery): read again.
            for (iface, path) in [("org.kde.kdeconnect.daemon", Some(ROOT)), ("org.freedesktop.DBus.Properties", None)] {
                let weak = Rc::downgrade(&phone);
                let sub = conn.subscribe_to_signal(Some(BUS), Some(iface), None, path, None, gio::DBusSignalFlags::NONE, move |_| {
                    if let Some(p) = weak.upgrade() {
                        p.refresh();
                    }
                });
                phone.subs.borrow_mut().push(sub);
            }
        }
        phone.refresh();
        phone
    }

    /// shortcut: watchers stay until the plugin turns off (they hold weak widgets only), fine for one per screen.
    fn watch(&self, f: impl Fn(&State) + 'static) {
        f(&self.state.borrow());
        self.watchers.borrow_mut().push(Box::new(f));
    }

    fn set(&self, state: State) {
        if *self.state.borrow() != state {
            self.state.replace(state);
            let s = self.state.borrow();
            self.watchers.borrow().iter().for_each(|f| f(&s));
        }
    }

    fn refresh(self: &Rc<Self>) {
        let Some(conn) = self.conn.clone() else { return };
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let state = read(&conn).await.unwrap_or_default();
            if let Some(p) = weak.upgrade() {
                p.set(state);
            }
        });
    }

    /// Runs `method` on one of the device's plugin objects (`object`, like "findmyphone").
    fn run(&self, object: &str, iface: &str, method: &'static str) {
        if is_gallery() {
            return eprintln!("kdeconnect: {method} (gallery: nothing sent)");
        }
        let (Some(conn), id) = (&self.conn, self.state.borrow().id.clone()) else { return };
        if id.is_empty() {
            return;
        }
        let path = format!("{ROOT}/devices/{id}/{object}");
        conn.call(Some(BUS), &path, iface, method, None, None, gio::DBusCallFlags::NONE, -1, gio::Cancellable::NONE, move |r| {
            if let Err(e) = r {
                eprintln!("kdeconnect: {method}: {e}");
            }
        });
    }
}

async fn call(conn: &gio::DBusConnection, path: &str, iface: &str, method: &str, args: Option<glib::Variant>) -> Option<glib::Variant> {
    conn.call_future(Some(BUS), path, iface, method, args.as_ref(), None, gio::DBusCallFlags::NONE, 2000).await.ok()
}

async fn prop<T: glib::variant::FromVariant>(conn: &gio::DBusConnection, path: &str, iface: &str, name: &str) -> Option<T> {
    let v = call(conn, path, "org.freedesktop.DBus.Properties", "Get", Some((iface, name).to_variant())).await?;
    v.child_value(0).as_variant()?.get()
}

/// Reads the first paired, reachable device. `None` when the daemon is not running.
async fn read(conn: &gio::DBusConnection) -> Option<State> {
    let ids = call(conn, ROOT, "org.kde.kdeconnect.daemon", "devices", Some((true, true).to_variant())).await?;
    let ids: Vec<String> = ids.child_value(0).get()?;
    let Some(id) = ids.into_iter().next() else { return Some(State::default()) };
    let dev = format!("{ROOT}/devices/{id}");
    let name = prop(conn, &dev, "org.kde.kdeconnect.device", "name").await.unwrap_or_default();
    let bat = format!("{dev}/battery");
    let iface = "org.kde.kdeconnect.device.battery";
    let has: bool = prop(conn, &bat, iface, "hasBattery").await.unwrap_or(false);
    let charge = if has { prop(conn, &bat, iface, "charge").await.unwrap_or(-1) } else { -1 };
    let charging = prop(conn, &bat, iface, "isCharging").await.unwrap_or(false);
    let plugins = call(conn, &dev, "org.kde.kdeconnect.device", "loadedPlugins", None)
        .await
        .and_then(|v| v.child_value(0).get())
        .unwrap_or_default();
    let net = format!("{dev}/connectivity_report");
    let iface = "org.kde.kdeconnect.device.connectivity_report";
    let network = prop(conn, &net, iface, "cellularNetworkType").await.unwrap_or_default();
    let signal = prop(conn, &net, iface, "cellularNetworkStrength").await.unwrap_or(-1);
    Some(State { id, name, charge, charging, network, signal, plugins })
}

/// "Pixel 7 · 79 %", or "Pixel 7 · 79 %, charging".
fn summary(s: &State) -> String {
    match battery(s) {
        None => s.name.clone(),
        Some(b) => format!("{} · {b}", s.name),
    }
}

/// "79 %", or "79 %, charging". `None` when the phone does not report it.
fn battery(s: &State) -> Option<String> {
    match (s.charge, s.charging) {
        (c, _) if c < 0 => None,
        (c, true) => Some(format!("{c} %, charging")),
        (c, false) => Some(format!("{c} %")),
    }
}

/// The symbolic icon for a signal strength of 0 to 4.
fn signal_icon(signal: i32) -> &'static str {
    match signal {
        ..=0 => "network-cellular-signal-none-symbolic",
        1 => "network-cellular-signal-weak-symbolic",
        2 => "network-cellular-signal-ok-symbolic",
        3 => "network-cellular-signal-good-symbolic",
        _ => "network-cellular-signal-excellent-symbolic",
    }
}

/// An extension object: it keeps the shared phone state alive while it exists.
macro_rules! extension {
    ($name:ident, $imp:ident, $type_name:literal) => {
        mod $imp {
            use super::*;

            #[derive(Default)]
            pub struct $name {
                pub(super) phone: RefCell<Option<Rc<Phone>>>,
            }

            #[glib::object_subclass]
            impl ObjectSubclass for $name {
                const NAME: &'static str = $type_name;
                type Type = super::$name;
            }

            impl ObjectImpl for $name {
                fn constructed(&self) {
                    self.parent_constructed();
                    self.phone.replace(Some(Phone::get()));
                }

                fn dispose(&self) {
                    self.phone.take();
                }
            }
        }

        glib::wrapper! {
            pub struct $name(ObjectSubclass<$imp::$name>);
        }

        impl $name {
            fn phone(&self) -> Option<Rc<Phone>> {
                self.imp().phone.borrow().clone()
            }
        }
    };
}

extension!(PhoneIcon, icon_imp, "KdeConnectPhoneIcon");
extension!(PhonePage, page_imp, "KdeConnectPhonePage");
extension!(PhoneKnobs, knobs_imp, "KdeConnectPhoneKnobs");

/// The gallery's fake phone.
fn gallery_phone(connected: bool, charge: i32, charging: bool) -> State {
    match connected {
        true => State {
            id: "gallery".into(),
            name: "Pixel 7".into(),
            charge,
            charging,
            network: "5G".into(),
            signal: 3,
            plugins: ACTIONS.iter().map(|a| a.2.to_string()).collect(),
        },
        false => State::default(),
    }
}

impl Extension for PhoneKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder()
            .title("Phone")
            .subtitle("KDE Connect plugin")
            .show_enable_switch(true)
            .enable_expansion(true)
            .build();
        let charge = adw::SpinRow::with_range(0.0, 100.0, 5.0);
        charge.set_title("Battery %");
        charge.set_value(64.0);
        let charging = adw::SwitchRow::builder().title("Charging").build();
        section.add_row(&charge);
        section.add_row(&charging);
        let phone = self.phone();
        let (s, c, ch) = (section.downgrade(), charge.downgrade(), charging.downgrade());
        let apply = Rc::new(move || {
            let (Some(p), Some(s), Some(c), Some(ch)) = (&phone, s.upgrade(), c.upgrade(), ch.upgrade()) else { return };
            p.set(gallery_phone(s.enables_expansion(), c.value() as i32, ch.is_active()));
        });
        let a = apply.clone();
        section.connect_enable_expansion_notify(move |_| a());
        let a = apply.clone();
        charge.connect_value_notify(move |_| a());
        charging.connect_active_notify(move |_| apply());
        section.upcast()
    }
}

impl Extension for PhoneIcon {
    fn create(&self) -> gtk::Widget {
        let icon = gtk::Image::from_icon_name("phone-symbolic");
        let label = gtk::Label::new(None);
        let row = gtk::Box::builder().spacing(4).visible(false).build();
        row.append(&icon);
        row.append(&label);
        if let Some(phone) = self.phone() {
            let (r, l) = (row.downgrade(), label.downgrade());
            phone.watch(move |s| {
                let (Some(row), Some(label)) = (r.upgrade(), l.upgrade()) else { return };
                row.set_visible(!s.id.is_empty());
                row.set_tooltip_text(Some(&summary(s)));
                label.set_label(&if s.charge >= 0 { format!("{} %", s.charge) } else { String::new() });
                label.set_visible(s.charge >= 0);
            });
        }
        row.upcast()
    }
}

impl Extension for PhonePage {
    fn create(&self) -> gtk::Widget {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .css_classes(["island-page", "panel"])
            .width_request(360)
            .build();

        // The phone: name, battery and signal.
        let top = gtk::Box::builder().spacing(14).build();
        top.append(&gtk::Image::builder().icon_name("phone-symbolic").pixel_size(40).build());
        let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).valign(gtk::Align::Center).build();
        let name = gtk::Label::builder().css_classes(["title-4"]).xalign(0.0).build();
        let details = gtk::Box::builder().spacing(12).build();
        let battery_icon = gtk::Image::new();
        let battery_text = gtk::Label::builder().css_classes(["dim-label"]).build();
        let signal_icon_ = gtk::Image::new();
        let signal_text = gtk::Label::builder().css_classes(["dim-label"]).build();
        let bat = gtk::Box::builder().spacing(4).build();
        bat.append(&battery_icon);
        bat.append(&battery_text);
        let sig = gtk::Box::builder().spacing(4).build();
        sig.append(&signal_icon_);
        sig.append(&signal_text);
        details.append(&bat);
        details.append(&sig);
        texts.append(&name);
        texts.append(&details);
        top.append(&texts);
        root.append(&top);

        // The actions, side by side: an icon above a label.
        let actions = gtk::Box::builder().spacing(6).homogeneous(true).build();
        let mut buttons = Vec::new();
        let phone = self.phone();
        for (label, icon, plugin, object, iface, method) in ACTIONS {
            let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            content.append(&gtk::Image::builder().icon_name(icon).pixel_size(20).build());
            content.append(&gtk::Label::builder().label(label).css_classes(["caption"]).build());
            let button = gtk::Button::builder().child(&content).css_classes(["tile-button"]).build();
            let p = phone.as_ref().map(Rc::downgrade);
            button.connect_clicked(move |_| {
                if let Some(p) = p.as_ref().and_then(Weak::upgrade) {
                    p.run(object, iface, method);
                }
            });
            actions.append(&button);
            buttons.push((plugin, button.downgrade()));
        }
        root.append(&actions);

        // Everything else is in the KDE Connect app.
        if let Some(app) = gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(APP)) {
            let open = gtk::Button::builder().label("Open KDE Connect").css_classes(["pill"]).halign(gtk::Align::Center).build();
            open.connect_clicked(move |_| {
                if let Err(e) = app.launch(&[], gio::AppLaunchContext::NONE) {
                    eprintln!("kdeconnect: cannot open the app: {e}");
                }
                // Activating the page's action again closes it.
                if let Some(shell) = gio::Application::default() {
                    shell.activate_action(PAGE, None);
                }
            });
            root.append(&open);
        }

        if let Some(phone) = phone {
            let (n, bi, bt, si, st) =
                (name.downgrade(), bat.downgrade(), battery_text.downgrade(), sig.downgrade(), signal_text.downgrade());
            let sicon = signal_icon_.downgrade();
            phone.watch(move |s| {
                let (Some(n), Some(bi), Some(bt), Some(si), Some(st), Some(sicon)) =
                    (n.upgrade(), bi.upgrade(), bt.upgrade(), si.upgrade(), st.upgrade(), sicon.upgrade())
                else {
                    return;
                };
                n.set_label(if s.id.is_empty() { "No phone" } else { &s.name });
                bi.set_visible(s.charge >= 0);
                if let Some(icon) = bi.first_child().and_downcast::<gtk::Image>() {
                    // Adwaita has one icon per 10 %.
                    let level = (s.charge.clamp(0, 100) + 5) / 10 * 10;
                    let charging = if s.charging { "-charging" } else { "" };
                    icon.set_icon_name(Some(&format!("battery-level-{level}{charging}-symbolic")));
                }
                bt.set_label(&battery(s).unwrap_or_default());
                si.set_visible(s.signal >= 0);
                sicon.set_icon_name(Some(signal_icon(s.signal)));
                st.set_label(&s.network);
                for (plugin, b) in &buttons {
                    if let Some(b) = b.upgrade() {
                        b.set_sensitive(s.plugins.iter().any(|p| p == plugin));
                    }
                }
            });
        }
        root.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<PhoneIcon>(module, Point::StatusIcon);
        implement::<PhonePage>(module, Point::IslandPage);
        implement::<PhoneKnobs>(module, Point::GalleryKnobs);
    }
}
