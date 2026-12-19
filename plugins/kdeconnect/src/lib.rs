//! A nirikara plugin: the phone paired with KDE Connect (`kdeconnectd`).
//! - Quick tile: the phone and its battery; a click opens the phone page.
//! - Status icon: the phone's battery, by default only while it is low (the
//!   "Show in Island" option). A click opens the phone page.
//! - Island page: battery and signal, actions (ring, send the clipboard, browse
//!   files), and a button that opens the KDE Connect app.
//!
//! They read one shared [`Phone`] state, which follows the daemon over D-Bus.
//! In the gallery, nothing talks to the daemon: knobs set a fake phone.

use gtk::glib::{self, subclass::prelude::*};
use gtk::{gio, prelude::*};
use adw::prelude::*;
use nirikara_plugin::{Extension, Point, Tile, implement, is_gallery, options};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::{Rc, Weak};

const BUS: &str = "org.kde.kdeconnect";
const ROOT: &str = "/modules/kdeconnect";
/// The plugin's module name, for its options.
const MODULE: &str = "kdeconnect";
/// The page's app action: the plugin's module id (see the plugin API).
const PAGE: &str = "plugin.kdeconnect";
/// The "Show in Island" option: (value, label). The first is the default.
const SHOW: [(&str, &str); 3] = [("low", "When Battery Is Low"), ("always", "Always"), ("never", "Never")];
/// Low battery, in percent.
const LOW: i32 = 20;

/// The "Show in Island" option's value.
fn show_in_island() -> String {
    options::get(MODULE, "island").filter(|v| SHOW.iter().any(|s| s.0 == v)).unwrap_or_else(|| SHOW[0].0.into())
}

/// Opens (or closes) the phone page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}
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

/// One of the page's buttons: a method of one of KDE Connect's device plugins.
struct Action {
    label: &'static str,
    tooltip: &'static str,
    icon: &'static str,
    /// The KDE Connect plugin that must be on for the phone.
    plugin: &'static str,
    /// The plugin's D-Bus object, under the device.
    object: &'static str,
    iface: &'static str,
    method: &'static str,
}

const ACTIONS: [Action; 3] = [
    Action {
        label: "Ring",
        tooltip: "Ring the phone, to find it",
        icon: "find-location-symbolic",
        plugin: "kdeconnect_findmyphone",
        object: "findmyphone",
        iface: "org.kde.kdeconnect.device.findmyphone",
        method: "ring",
    },
    Action {
        label: "Clipboard",
        tooltip: "Send the clipboard to the phone",
        icon: "edit-paste-symbolic",
        plugin: "kdeconnect_clipboard",
        object: "clipboard",
        iface: "org.kde.kdeconnect.device.clipboard",
        method: "sendClipboard",
    },
    Action {
        label: "Files",
        tooltip: "Browse the phone's files",
        icon: "folder-symbolic",
        plugin: "kdeconnect_sftp",
        object: "sftp",
        iface: "org.kde.kdeconnect.device.sftp",
        method: "startBrowsing",
    },
];

type Watcher = Box<dyn Fn(&State)>;

/// Follows the daemon while a status icon or tile exists.
struct Phone {
    state: RefCell<State>,
    watchers: RefCell<Vec<Watcher>>,
    conn: Option<gio::DBusConnection>,
    subs: RefCell<Vec<gio::SignalSubscription>>,
    /// Watches the plugin's options: a change shows them again.
    options: RefCell<Option<gio::FileMonitor>>,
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
            options: RefCell::default(),
        });
        PHONE.with(|p| p.replace(Rc::downgrade(&phone)));
        let weak = Rc::downgrade(&phone);
        phone.options.replace(options::watch(move || {
            if let Some(p) = weak.upgrade() {
                let s = p.state.borrow();
                p.watchers.borrow().iter().for_each(|f| f(&s));
            }
        }));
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
extension!(PhoneTile, tile_imp, "KdeConnectPhoneTile");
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
            plugins: ACTIONS.iter().map(|a| a.plugin.to_string()).collect(),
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
                let low = s.charge >= 0 && s.charge <= LOW && !s.charging;
                let show = match show_in_island().as_str() {
                    "always" => true,
                    "never" => false,
                    _ => low,
                };
                row.set_visible(!s.id.is_empty() && show);
                row.set_tooltip_text(Some(&summary(s)));
                label.set_label(&if s.charge >= 0 { format!("{} %", s.charge) } else { String::new() });
                label.set_visible(s.charge >= 0);
            });
        }
        row.upcast()
    }
}

impl Extension for PhoneTile {
    fn create(&self) -> gtk::Widget {
        let tile = Tile::new("phone-symbolic", "Phone");
        tile.button.connect_clicked(|_| toggle_page());
        if let Some(phone) = self.phone() {
            let (b, t, sub) = (tile.button.downgrade(), tile.title.downgrade(), tile.subtitle.downgrade());
            phone.watch(move |s| {
                let (Some(b), Some(t), Some(sub)) = (b.upgrade(), t.upgrade(), sub.upgrade()) else { return };
                let connected = !s.id.is_empty();
                b.set_sensitive(connected);
                t.set_label(if connected { &s.name } else { "Phone" });
                sub.set_label(&match connected {
                    true => battery(s).unwrap_or_default(),
                    false => "Not connected".into(),
                });
            });
        }
        tile.root.upcast()
    }
}

/// The settings app's page. Not an `extension!`: it must not start the D-Bus service.
mod prefs_imp {
    use super::*;

    #[derive(Default)]
    pub struct PhonePrefs;

    #[glib::object_subclass]
    impl ObjectSubclass for PhonePrefs {
        const NAME: &'static str = "KdeConnectPhonePrefs";
        type Type = super::PhonePrefs;
    }

    impl ObjectImpl for PhonePrefs {}
}

glib::wrapper! {
    pub struct PhonePrefs(ObjectSubclass<prefs_imp::PhonePrefs>);
}

impl Extension for PhonePrefs {
    fn create(&self) -> gtk::Widget {
        let labels: Vec<&str> = SHOW.iter().map(|s| s.1).collect();
        let row = adw::ComboRow::builder()
            .title("Show in Island")
            .subtitle("The phone's battery, next to the other icons")
            .model(&gtk::StringList::new(&labels))
            .build();
        let current = show_in_island();
        row.set_selected(SHOW.iter().position(|s| s.0 == current).unwrap_or(0) as u32);
        row.connect_selected_notify(|r| {
            if let Some(s) = SHOW.get(r.selected() as usize) {
                options::set(MODULE, "island", s.0);
            }
        });
        let group = adw::PreferencesGroup::builder().title("Options").build();
        group.add(&row);
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page.upcast()
    }
}

/// A line of the status card: an icon, a name, and a value on the right.
fn status_line(card: &gtk::Box, name: &str) -> (gtk::Box, gtk::Image, gtk::Label) {
    let row = gtk::Box::builder().spacing(10).margin_top(8).margin_bottom(8).margin_start(12).margin_end(12).build();
    let icon = gtk::Image::new();
    let value = gtk::Label::builder().css_classes(["dim-label", "numeric"]).build();
    row.append(&icon);
    row.append(&gtk::Label::builder().label(name).hexpand(true).xalign(0.0).build());
    row.append(&value);
    card.append(&row);
    (row, icon, value)
}

impl Extension for PhonePage {
    fn create(&self) -> gtk::Widget {
        // Laid out like the shell's System page: a title with a link to the full
        // app, a status card, then the actions.
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .width_request(340)
            .build();

        let head = gtk::Box::builder().spacing(6).build();
        let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        let name = gtk::Label::builder().css_classes(["title-4"]).xalign(0.0).build();
        let state = gtk::Label::builder().label("Not connected").css_classes(["caption", "dim-label"]).xalign(0.0).build();
        titles.append(&name);
        titles.append(&state);
        head.append(&titles);
        // Everything else is in the KDE Connect app.
        if let Some(app) = gio::AppInfo::all().into_iter().find(|a| a.id().as_deref() == Some(APP)) {
            let open = gtk::Button::builder()
                .icon_name("adw-external-link-symbolic")
                .tooltip_text("Open KDE Connect")
                .css_classes(["round"])
                .valign(gtk::Align::Center)
                .build();
            open.update_property(&[gtk::accessible::Property::Label("Open KDE Connect")]);
            open.connect_clicked(move |_| {
                // Activating the page's action again closes it.
                toggle_page();
                if is_gallery() {
                    return eprintln!("kdeconnect: open the app (gallery: not opened)");
                }
                nirikara_plugin::launch::app(&app);
            });
            head.append(&open);
        }
        root.append(&head);

        // Battery and mobile network, like the System page's card.
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["card"]).build();
        let (bat, bat_icon, bat_value) = status_line(&card, "Battery");
        let (net, net_icon, net_value) = status_line(&card, "Mobile Network");
        root.append(&card);

        // The actions, as tiles like quick settings.
        let actions = gtk::Box::builder().spacing(8).homogeneous(true).build();
        let mut buttons = Vec::new();
        let phone = self.phone();
        for a in &ACTIONS {
            let content = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
            content.append(&gtk::Image::from_icon_name(a.icon));
            content.append(&gtk::Label::builder().label(a.label).build());
            let button = gtk::Button::builder().child(&content).tooltip_text(a.tooltip).hexpand(true).build();
            let p = phone.as_ref().map(Rc::downgrade);
            let (object, iface, method) = (a.object, a.iface, a.method);
            button.connect_clicked(move |_| {
                if let Some(p) = p.as_ref().and_then(Weak::upgrade) {
                    p.run(object, iface, method);
                }
            });
            let tile = gtk::Box::builder().css_classes(["tile"]).build();
            tile.append(&button);
            actions.append(&tile);
            buttons.push((a.plugin, button.downgrade()));
        }
        root.append(&actions);

        if let Some(phone) = phone {
            let w = (name.downgrade(), state.downgrade(), card.downgrade(), bat.downgrade(), net.downgrade());
            let v = (bat_icon.downgrade(), bat_value.downgrade(), net_icon.downgrade(), net_value.downgrade());
            phone.watch(move |s| {
                let (Some(name), Some(state), Some(card), Some(bat), Some(net)) =
                    (w.0.upgrade(), w.1.upgrade(), w.2.upgrade(), w.3.upgrade(), w.4.upgrade())
                else {
                    return;
                };
                let (Some(bat_icon), Some(bat_value), Some(net_icon), Some(net_value)) =
                    (v.0.upgrade(), v.1.upgrade(), v.2.upgrade(), v.3.upgrade())
                else {
                    return;
                };
                let connected = !s.id.is_empty();
                name.set_label(if connected { &s.name } else { "Phone" });
                state.set_visible(!connected);
                card.set_visible(connected && (s.charge >= 0 || s.signal >= 0));
                bat.set_visible(s.charge >= 0);
                // Adwaita has one icon per 10 %.
                let level = (s.charge.clamp(0, 100) + 5) / 10 * 10;
                let charging = if s.charging { "-charging" } else { "" };
                bat_icon.set_icon_name(Some(&format!("battery-level-{level}{charging}-symbolic")));
                bat_value.set_label(&battery(s).unwrap_or_default());
                net.set_visible(s.signal >= 0);
                net_icon.set_icon_name(Some(signal_icon(s.signal)));
                net_value.set_label(&s.network);
                for (plugin, b) in &buttons {
                    if let Some(b) = b.upgrade() {
                        b.set_sensitive(connected && s.plugins.iter().any(|p| p == plugin));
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
        implement::<PhoneTile>(module, Point::QuickTile);
        implement::<PhonePrefs>(module, Point::Prefs);
        implement::<PhoneKnobs>(module, Point::GalleryKnobs);
    }
}
