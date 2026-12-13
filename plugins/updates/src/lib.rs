//! A niri-gtk-shell plugin: an island icon with the number of pending updates,
//! from `checkupdates` (pacman-contrib). Hidden when the system is up to date.
//! Built as `libupdates.so`; install it next to `updates.plugin` (see docs/PLUGINS.md).
//! In the gallery it runs nothing: a knob sets the count.

use gtk::glib::{self, subclass::prelude::*};
use gtk::{gio, prelude::*};
use adw::prelude::*;
use niri_gtk_shell_plugin::{Extension, Point, implement, is_gallery};
use std::ffi::c_void;

/// How often to check, in seconds.
const EVERY: u32 = 3600;
/// The gallery's starting count.
const GALLERY_COUNT: u32 = 3;

thread_local! {
    /// The live icon object, for the gallery's knob.
    static ICON: glib::WeakRef<UpdatesIcon> = glib::WeakRef::new();
}

mod imp {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::UpdatesIcon)]
    pub struct UpdatesIcon {
        /// Pending updates.
        #[property(get, set)]
        pub count: Cell<u32>,
        pub timer: RefCell<Option<glib::SourceId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesIcon {
        const NAME: &'static str = "NiriShellUpdatesIcon";
        type Type = super::UpdatesIcon;
    }

    #[glib::derived_properties]
    impl ObjectImpl for UpdatesIcon {
        /// The plugin turned on: check now, then every hour.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            ICON.with(|i| i.set(Some(&*obj)));
            if is_gallery() {
                obj.set_count(GALLERY_COUNT);
                return;
            }
            obj.check();
            let weak = obj.downgrade();
            let id = glib::timeout_add_seconds_local(EVERY, move || {
                if let Some(o) = weak.upgrade() {
                    o.check();
                }
                glib::ControlFlow::Continue
            });
            self.timer.replace(Some(id));
        }

        /// The plugin turned off.
        fn dispose(&self) {
            if let Some(id) = self.timer.take() {
                id.remove();
            }
        }
    }
}

glib::wrapper! {
    pub struct UpdatesIcon(ObjectSubclass<imp::UpdatesIcon>);
}

impl UpdatesIcon {
    fn check(&self) {
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let n = pending().await;
            if let (Some(o), Some(n)) = (weak.upgrade(), n) {
                o.set_count(n);
            }
        });
    }
}

/// `checkupdates` prints one line per update, and exits with 2 when there is none.
/// `None` when it is missing or fails (no network): keep the last count.
async fn pending() -> Option<u32> {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let proc = gio::Subprocess::newv(&["checkupdates".as_ref()], flags).ok()?;
    let (out, _) = proc.communicate_utf8_future(None).await.ok()?;
    match proc.exit_status() {
        0 | 2 => Some(out.map_or(0, |o| o.lines().filter(|l| !l.trim().is_empty()).count() as u32)),
        _ => None,
    }
}

impl Extension for UpdatesIcon {
    fn create(&self) -> gtk::Widget {
        let icon = gtk::Image::from_icon_name("software-update-available-symbolic");
        let label = gtk::Label::new(None);
        let row = gtk::Box::builder().spacing(4).build();
        row.append(&icon);
        row.append(&label);
        self.bind_property("count", &label, "label").sync_create().build();
        self.bind_property("count", &row, "visible").transform_to(|_, n: u32| Some(n > 0)).sync_create().build();
        self.bind_property("count", &row, "tooltip-text")
            .transform_to(|_, n: u32| Some(format!("{n} updates available")))
            .sync_create()
            .build();
        row.upcast()
    }
}

mod knobs_imp {
    use super::*;

    #[derive(Default)]
    pub struct UpdatesKnobs;

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesKnobs {
        const NAME: &'static str = "NiriShellUpdatesKnobs";
        type Type = super::UpdatesKnobs;
    }

    impl ObjectImpl for UpdatesKnobs {}
}

glib::wrapper! {
    /// Gallery only: sets the fake count.
    pub struct UpdatesKnobs(ObjectSubclass<knobs_imp::UpdatesKnobs>);
}

impl Extension for UpdatesKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("System Updates").subtitle("Plugin").build();
        let count = adw::SpinRow::with_range(0.0, 500.0, 1.0);
        count.set_title("Pending Updates");
        count.set_value(GALLERY_COUNT.into());
        count.connect_value_notify(|r| {
            if let Some(icon) = ICON.with(|i| i.upgrade()) {
                icon.set_count(r.value() as u32);
            }
        });
        section.add_row(&count);
        section.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<UpdatesIcon>(module, Point::StatusIcon);
        implement::<UpdatesKnobs>(module, Point::GalleryKnobs);
    }
}
