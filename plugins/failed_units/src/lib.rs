//! A nirikara plugin: failed systemd units, of the system and of the user.
//! - Status icon: a quiet warning, only while a unit has failed. A click opens the page.
//! - Island page: the failed units. Each row restarts its unit, or opens its
//!   logs (`journalctl`) in the default terminal (xdg-terminal-exec).
//!
//! They read one shared [`Units`] state. It follows systemd over D-Bus, on the
//! system bus and on the session bus, with no polling. When a bus or systemd is
//! missing (in CI), that bus has no failed units.
//! In the gallery, nothing talks to systemd: a knob sets the fake units.

use adw::prelude::*;
use gtk::gio;
use gtk::glib::{self, subclass::prelude::*};
use nirikara_plugin::{Extension, Point, implement, is_gallery, launch};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const UNIT: &str = "org.freedesktop.systemd1.Unit";
/// The page's app action: the plugin's module id (see the plugin API).
const PAGE: &str = "plugin.failed_units";
/// The gallery's starting number of failed units.
const GALLERY_COUNT: usize = 3;
/// Many changes come at once (a boot, a reload): read the list once they stop.
const SETTLE_MS: u64 = 300;

/// Where a unit runs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bus {
    System,
    User,
}

/// A failed unit.
#[derive(Clone, Debug, PartialEq)]
struct Unit {
    bus: Bus,
    /// "backup.service"
    name: String,
    /// "Nightly Backup". It may be empty.
    description: String,
}

/// The gallery's fake units: the first `n` of them.
fn fake(n: usize) -> Vec<Unit> {
    let unit = |bus, name: &str, description: &str| Unit { bus, name: name.into(), description: description.into() };
    let all = [
        unit(Bus::System, "systemd-timesyncd.service", "Network Time Synchronization"),
        unit(Bus::System, "backup.service", "Nightly Backup"),
        unit(Bus::User, "syncthing.service", "Syncthing - Open Source Continuous File Synchronization"),
        unit(Bus::User, "mpd.service", "Music Player Daemon"),
    ];
    all.into_iter().take(n).collect()
}

/// "1 failed unit", "3 failed units", or "No failed units".
fn summary(n: usize) -> String {
    match n {
        0 => "No failed units".into(),
        1 => "1 failed unit".into(),
        n => format!("{n} failed units"),
    }
}

/// The command that shows a unit's logs, from the end. The name is an argument
/// of its own: no shell reads it.
fn logs_command(unit: &Unit) -> Vec<String> {
    let mut argv = vec!["xdg-terminal-exec".to_string(), "journalctl".into()];
    if unit.bus == Bus::User {
        argv.push("--user".into());
    }
    argv.extend(["--pager-end".into(), format!("--unit={}", unit.name)]);
    argv
}

/// The units in a `ListUnitsFiltered` reply, `(a(ssssssouso))`.
fn parse(bus: Bus, reply: &glib::Variant) -> Vec<Unit> {
    let list = reply.child_value(0);
    list.iter()
        .filter(|u| u.child_value(3).str() == Some("failed"))
        .filter_map(|u| {
            let name = u.child_value(0).str()?.to_string();
            let description = u.child_value(1).str().unwrap_or_default().to_string();
            Some(Unit { bus, name, description })
        })
        .collect()
}

/// Opens (or closes) the page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}

/// Called on each change. It returns false when its widgets are gone.
type Watcher = Box<dyn Fn(&[Unit]) -> bool>;

/// Follows systemd while a status icon or page object exists.
struct Units {
    list: RefCell<Vec<Unit>>,
    watchers: RefCell<Vec<Watcher>>,
    buses: Vec<(Bus, gio::DBusConnection)>,
    subs: RefCell<Vec<gio::SignalSubscription>>,
    /// A read waits for the changes to settle.
    pending: RefCell<Option<glib::SourceId>>,
    /// Grows with each read: an older read that ends late is dropped.
    generation: Cell<u32>,
}

thread_local! {
    static UNITS: RefCell<Weak<Units>> = RefCell::default();
}

impl Units {
    /// The shared state: made by the first user, gone with the last one.
    fn get() -> Rc<Units> {
        if let Some(u) = UNITS.with(|u| u.borrow().upgrade()) {
            return u;
        }
        let gallery = is_gallery();
        let buses = match gallery {
            true => vec![],
            false => [(Bus::System, gio::BusType::System), (Bus::User, gio::BusType::Session)]
                .into_iter()
                .filter_map(|(bus, t)| Some((bus, gio::bus_get_sync(t, gio::Cancellable::NONE).ok()?)))
                .collect(),
        };
        let units = Rc::new(Units {
            list: RefCell::new(if gallery { fake(GALLERY_COUNT) } else { vec![] }),
            watchers: RefCell::default(),
            buses,
            subs: RefCell::default(),
            pending: RefCell::default(),
            generation: Cell::new(0),
        });
        UNITS.with(|u| u.replace(Rc::downgrade(&units)));
        for (_, conn) in &units.buses {
            // A unit came, went, or a job ended (a start that failed).
            let weak = Rc::downgrade(&units);
            let sub = conn.subscribe_to_signal(
                Some(SYSTEMD),
                Some(MANAGER),
                None,
                Some(PATH),
                None,
                gio::DBusSignalFlags::NONE,
                move |s| {
                    if matches!(s.signal_name, "UnitNew" | "UnitRemoved" | "JobRemoved" | "Reloading")
                        && let Some(u) = weak.upgrade()
                    {
                        u.refresh_soon();
                    }
                },
            );
            units.subs.borrow_mut().push(sub);
            // A running unit crashed, or a failed one started again.
            let weak = Rc::downgrade(&units);
            let props = "org.freedesktop.DBus.Properties";
            let sub = conn.subscribe_to_signal(
                Some(SYSTEMD),
                Some(props),
                Some("PropertiesChanged"),
                None,
                Some(UNIT),
                gio::DBusSignalFlags::NONE,
                move |s| {
                    let changed = s.parameters.child_value(1);
                    if glib::VariantDict::new(Some(&changed)).contains("ActiveState")
                        && let Some(u) = weak.upgrade()
                    {
                        u.refresh_soon();
                    }
                },
            );
            units.subs.borrow_mut().push(sub);
            // systemd sends these signals only to the clients that subscribe.
            conn.call(
                Some(SYSTEMD),
                PATH,
                MANAGER,
                "Subscribe",
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                -1,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
        units.refresh();
        units
    }

    /// Calls `f` now and on each change, while it returns true.
    fn watch(&self, f: impl Fn(&[Unit]) -> bool + 'static) {
        if f(&self.list.borrow()) {
            self.watchers.borrow_mut().push(Box::new(f));
        }
    }

    fn set(&self, list: Vec<Unit>) {
        if *self.list.borrow() == list {
            return;
        }
        self.list.replace(list);
        let list = self.list.borrow().clone();
        // Taken out while they run: a watcher may add another one.
        let mut watchers = self.watchers.take();
        watchers.retain(|f| f(&list));
        watchers.append(&mut self.watchers.borrow_mut());
        self.watchers.replace(watchers);
    }

    /// Reads the list once the changes settle.
    fn refresh_soon(self: &Rc<Self>) {
        if self.pending.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(SETTLE_MS), move || {
            if let Some(u) = weak.upgrade() {
                u.pending.take();
                u.refresh();
            }
        });
        self.pending.replace(Some(id));
    }

    /// Reads the failed units of each bus. A bus with no systemd has none.
    fn refresh(self: &Rc<Self>) {
        if self.buses.is_empty() {
            return;
        }
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let buses = self.buses.clone();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut list = Vec::new();
            for (bus, conn) in buses {
                let args = (vec!["failed"],).to_variant();
                let reply = conn
                    .call_future(
                        Some(SYSTEMD),
                        PATH,
                        MANAGER,
                        "ListUnitsFiltered",
                        Some(&args),
                        None,
                        gio::DBusCallFlags::NO_AUTO_START,
                        5000,
                    )
                    .await;
                list.extend(reply.map(|r| parse(bus, &r)).unwrap_or_default());
            }
            if let Some(u) = weak.upgrade().filter(|u| u.generation.get() == generation) {
                u.set(list);
            }
        });
    }

    /// Restarts a unit. A system unit may ask for a password, through the shell's
    /// polkit agent. `done` runs when systemd answers.
    fn restart(&self, unit: &Unit, done: impl FnOnce() + 'static) {
        if is_gallery() {
            eprintln!("failed units: restart {} (gallery: nothing runs)", unit.name);
            return done();
        }
        let Some((_, conn)) = self.buses.iter().find(|(b, _)| *b == unit.bus) else { return done() };
        let name = unit.name.clone();
        let args = (name.as_str(), "replace").to_variant();
        let flags = gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION | gio::DBusCallFlags::NO_AUTO_START;
        // No timeout: the password dialog waits for the user.
        conn.call(
            Some(SYSTEMD),
            PATH,
            MANAGER,
            "RestartUnit",
            Some(&args),
            None,
            flags,
            i32::MAX,
            gio::Cancellable::NONE,
            move |r| {
                if let Err(e) = r {
                    eprintln!("failed units: restart {name}: {e}");
                }
                done();
            },
        );
    }
}

impl Drop for Units {
    fn drop(&mut self) {
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        for (_, conn) in &self.buses {
            conn.call(
                Some(SYSTEMD),
                PATH,
                MANAGER,
                "Unsubscribe",
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                -1,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }
}

/// An extension object: it keeps the shared state alive while it exists.
macro_rules! extension {
    ($name:ident, $imp:ident, $type_name:literal) => {
        mod $imp {
            use super::*;

            #[derive(Default)]
            pub struct $name {
                pub(super) units: RefCell<Option<Rc<Units>>>,
            }

            #[glib::object_subclass]
            impl ObjectSubclass for $name {
                const NAME: &'static str = $type_name;
                type Type = super::$name;
            }

            impl ObjectImpl for $name {
                fn constructed(&self) {
                    self.parent_constructed();
                    self.units.replace(Some(Units::get()));
                }

                fn dispose(&self) {
                    self.units.take();
                }
            }
        }

        glib::wrapper! {
            pub struct $name(ObjectSubclass<$imp::$name>);
        }

        impl $name {
            fn units(&self) -> Option<Rc<Units>> {
                self.imp().units.borrow().clone()
            }
        }
    };
}

extension!(FailedIcon, icon_imp, "NirikaraFailedUnitsIcon");
extension!(FailedPage, page_imp, "NirikaraFailedUnitsPage");
extension!(FailedKnobs, knobs_imp, "NirikaraFailedUnitsKnobs");

impl Extension for FailedIcon {
    fn create(&self) -> gtk::Widget {
        let icon = gtk::Image::builder().icon_name("dialog-warning-symbolic").visible(false).build();
        if let Some(units) = self.units() {
            let weak = icon.downgrade();
            units.watch(move |list| {
                let Some(icon) = weak.upgrade() else { return false };
                icon.set_visible(!list.is_empty());
                icon.set_tooltip_text(Some(&summary(list.len())));
                true
            });
        }
        // A click opens the page: the shell handles it.
        icon.upcast()
    }
}

impl Extension for FailedKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("Failed Units").subtitle("Plugin").build();
        let count = adw::SpinRow::with_range(0.0, fake(usize::MAX).len() as f64, 1.0);
        count.set_title("Failed Units");
        count.set_value(GALLERY_COUNT as f64);
        let units = self.units();
        count.connect_value_notify(move |r| {
            if let Some(u) = &units {
                u.set(fake(r.value() as usize));
            }
        });
        section.add_row(&count);
        section.upcast()
    }
}

/// A row: the unit's description and name, and its two buttons.
fn row(units: &Weak<Units>, unit: &Unit) -> adw::ActionRow {
    let (title, subtitle) = match unit.description.as_str() {
        "" => (unit.name.as_str(), ""),
        d if d == unit.name => (unit.name.as_str(), ""),
        d => (d, unit.name.as_str()),
    };
    // One line each: a long description shows whole in the tooltip.
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .title_lines(1)
        .subtitle_lines(1)
        .use_markup(false)
        .tooltip_text(title)
        .build();
    let button = |icon: &str, label: &str| {
        let b = gtk::Button::builder()
            .icon_name(icon)
            .tooltip_text(label)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        b.update_property(&[gtk::accessible::Property::Label(label)]);
        row.add_suffix(&b);
        b
    };
    let restart = button("view-refresh-symbolic", "Restart");
    let (units, u) = (units.clone(), unit.clone());
    restart.connect_clicked(move |b| {
        let Some(units) = units.upgrade() else { return };
        // Until systemd answers: a restart that fails leaves the row in the list.
        b.set_sensitive(false);
        let weak = b.downgrade();
        units.restart(&u, move || {
            if let Some(b) = weak.upgrade() {
                b.set_sensitive(true);
            }
        });
    });
    let logs = button("utilities-terminal-symbolic", "Show Logs");
    let u = unit.clone();
    logs.connect_clicked(move |_| {
        toggle_page();
        let argv = logs_command(&u);
        if is_gallery() {
            return eprintln!("failed units: {} (gallery: nothing runs)", argv.join(" "));
        }
        launch::command(&argv.iter().map(String::as_str).collect::<Vec<_>>());
    });
    row
}

/// Rebuilds the page's groups: the system units, then the user units.
fn fill(units: &Weak<Units>, state: &gtk::Label, groups: &gtk::Box, list: &[Unit]) {
    state.set_label(&summary(list.len()));
    while let Some(child) = groups.first_child() {
        groups.remove(&child);
    }
    for (bus, title) in [(Bus::System, "System"), (Bus::User, "User")] {
        let mine: Vec<&Unit> = list.iter().filter(|u| u.bus == bus).collect();
        if mine.is_empty() {
            continue;
        }
        // Like the Bluetooth page: a heading, then a boxed list.
        groups.append(&gtk::Label::builder().label(title).css_classes(["heading"]).xalign(0.0).build());
        let group =
            gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        for unit in mine {
            group.append(&row(units, unit));
        }
        groups.append(&group);
    }
}

impl Extension for FailedPage {
    fn create(&self) -> gtk::Widget {
        // Laid out like the other plugin pages: a title, a state line, then the list.
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .width_request(340)
            .build();
        let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        titles.append(&gtk::Label::builder().label("Failed Units").css_classes(["title-4"]).xalign(0.0).build());
        let state = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).build();
        titles.append(&state);
        root.append(&titles);
        let groups = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
        // A long list scrolls, so the page stays on screen.
        let scroll = gtk::ScrolledWindow::builder()
            .child(&groups)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(400)
            .build();
        root.append(&scroll);
        if let Some(units) = self.units() {
            let weak = Rc::downgrade(&units);
            let (s, g) = (state.downgrade(), groups.downgrade());
            units.watch(move |list| {
                let (Some(s), Some(g)) = (s.upgrade(), g.upgrade()) else { return false };
                fill(&weak, &s, &g, list);
                true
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
        implement::<FailedIcon>(module, Point::StatusIcon);
        implement::<FailedPage>(module, Point::IslandPage);
        implement::<FailedKnobs>(module, Point::GalleryKnobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_the_units() {
        assert_eq!(summary(0), "No failed units");
        assert_eq!(summary(1), "1 failed unit");
        assert_eq!(summary(3), "3 failed units");
    }

    #[test]
    fn logs_open_the_right_journal() {
        let unit = |bus| Unit { bus, name: "-.mount".into(), description: String::new() };
        assert_eq!(
            logs_command(&unit(Bus::System)),
            ["xdg-terminal-exec", "journalctl", "--pager-end", "--unit=-.mount"]
        );
        assert_eq!(
            logs_command(&unit(Bus::User)),
            ["xdg-terminal-exec", "journalctl", "--user", "--pager-end", "--unit=-.mount"]
        );
    }

    #[test]
    fn parse_keeps_only_failed_units() {
        let path = glib::variant::ObjectPath::try_from("/org/freedesktop/systemd1/unit/x").unwrap();
        let entry = |name: &str, desc: &str, active: &str| {
            (name, desc, "loaded", active, "failed", "", path.clone(), 0u32, "", path.clone()).to_variant()
        };
        let ty = glib::VariantTy::new("(ssssssouso)").unwrap();
        let list = glib::Variant::array_from_iter_with_type(
            ty,
            [entry("a.service", "A", "failed"), entry("b.service", "", "active")],
        );
        let reply = glib::Variant::tuple_from_iter([list]);
        let units = parse(Bus::User, &reply);
        assert_eq!(units, vec![Unit { bus: Bus::User, name: "a.service".into(), description: "A".into() }]);
    }
}
