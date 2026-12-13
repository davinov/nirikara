//! A niri-gtk-shell plugin: the phone paired with KDE Connect (`kdeconnectd`).
//! - Status icon: the phone's battery, while the phone is reachable.
//! - Quick tile: the phone's name; a click rings it ("find my phone").
//!
//! Both read one shared [`Phone`] state, which follows the daemon over D-Bus.
//! In the gallery, nothing talks to the daemon: knobs set a fake phone.

use gtk::glib::{self, subclass::prelude::*};
use gtk::{gio, prelude::*};
use adw::prelude::*;
use niri_gtk_shell_plugin::{Extension, Point, Tile, implement, is_gallery};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::{Rc, Weak};

const BUS: &str = "org.kde.kdeconnect";
const ROOT: &str = "/modules/kdeconnect";

/// The first paired, reachable phone. Empty `id` when there is none.
#[derive(Clone, Default, PartialEq)]
struct State {
    id: String,
    name: String,
    /// -1 when the phone does not report it.
    charge: i32,
    charging: bool,
}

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

    fn ring(&self) {
        if is_gallery() {
            return eprintln!("kdeconnect: ring (gallery: nothing sent)");
        }
        let (Some(conn), id) = (&self.conn, self.state.borrow().id.clone()) else { return };
        if id.is_empty() {
            return;
        }
        let path = format!("{ROOT}/devices/{id}/findmyphone");
        let iface = "org.kde.kdeconnect.device.findmyphone";
        conn.call(Some(BUS), &path, iface, "ring", None, None, gio::DBusCallFlags::NONE, -1, gio::Cancellable::NONE, |r| {
            if let Err(e) = r {
                eprintln!("kdeconnect: ring: {e}");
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
    Some(State { id, name, charge, charging })
}

/// "Pixel 7 · 79 %", or "Pixel 7 · 79 %, charging".
fn summary(s: &State) -> String {
    match (s.charge, s.charging) {
        (c, _) if c < 0 => s.name.clone(),
        (c, true) => format!("{} · {c} %, charging", s.name),
        (c, false) => format!("{} · {c} %", s.name),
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
extension!(PhoneTile, tile_imp, "KdeConnectPhoneTile");
extension!(PhoneKnobs, knobs_imp, "KdeConnectPhoneKnobs");

/// The gallery's fake phone.
fn gallery_phone(connected: bool, charge: i32, charging: bool) -> State {
    match connected {
        true => State { id: "gallery".into(), name: "Pixel 7".into(), charge, charging },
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

impl Extension for PhoneTile {
    fn create(&self) -> gtk::Widget {
        let tile = Tile::new("phone-symbolic", "Phone");
        tile.root.set_tooltip_text(Some("Ring the phone"));
        if let Some(phone) = self.phone() {
            let p = Rc::downgrade(&phone);
            tile.button.connect_clicked(move |_| {
                if let Some(p) = p.upgrade() {
                    p.ring();
                }
            });
            let (root, title, subtitle) = (tile.root.downgrade(), tile.title.downgrade(), tile.subtitle.downgrade());
            phone.watch(move |s| {
                let (Some(root), Some(title), Some(subtitle)) = (root.upgrade(), title.upgrade(), subtitle.upgrade()) else { return };
                let on = !s.id.is_empty();
                root.set_sensitive(on);
                title.set_label(if on { &s.name } else { "Phone" });
                subtitle.set_label(&match (on, s.charge) {
                    (false, _) => "Not connected".to_string(),
                    (true, c) if c >= 0 => format!("{c} % · Ring"),
                    (true, _) => "Ring".to_string(),
                });
            });
        }
        tile.root.upcast()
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
        implement::<PhoneTile>(module, Point::QuickTile);
        implement::<PhoneKnobs>(module, Point::GalleryKnobs);
    }
}
