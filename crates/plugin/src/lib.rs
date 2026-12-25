//! The plugin API: GObject interfaces with a C ABI, so a plugin does not need the
//! shell's compiler or crate versions, only the same [`API`] version.
//!
//! A plugin is a libpeas module. Its `.plugin` file says `X-Niri-Shell-API=2`. Its
//! library exports `peas_register_types`, which registers one GObject type per
//! extension point it implements. The shell creates one object per extension point
//! while the plugin is on, and drops it when it turns off: an object's life is the
//! plugin's life, so a service starts in `constructed` and stops in `dispose`.
//!
//! Extension points (each one is an interface with one method, `create`, which
//! returns a new widget, transfer full; it is called once per screen):
//! - `NirikaraStatusIcon`: an icon in the island, between the clock and the shell's
//!   icons. A click opens the plugin's island page when it has one; otherwise the
//!   widget handles its own clicks.
//! - `NirikaraIslandPage`: a page in the island (380 px wide), opened by a click
//!   on the plugin's status icon. It is also an app action named after the plugin's
//!   module (`plugin.<name>`): activate it again to close the page.
//! - `NirikaraQuickTile`: a tile in quick settings.
//! - `NirikaraCalendarItem`: a widget under the calendar, on the island's calendar page.
//! - `NirikaraGalleryKnobs`: rows for the gallery's Hardware tab, which set the
//!   plugin's fake state. Created once, and only in the gallery.
//! - `NirikaraPrefs`: the plugin's page in the settings app, an `AdwPreferencesPage`
//!   with the groups and rows the plugin wants. The app adds the plugin's
//!   description on top. Created there, not in the shell, so its object must not
//!   start the plugin's service. Store the values with [`options`].
//!
//! In the gallery ([`is_gallery`]), a plugin must not touch the system: it shows
//! fake data instead of running its service.
//!
//! The shell registers the interfaces ([`register`]); a plugin finds them by name.

use gtk::glib::{self, gobject_ffi, translate::*};
use gtk::prelude::*;
use std::ffi::{CString, c_void};

/// The TOML crate that [`options`] uses, so a plugin builds values of the same version.
pub use toml;

/// Bumped when an interface changes, or how a plugin must behave. The shell loads only plugins with its version.
/// 2: the gallery is marked by the program name, no longer by `NIRIKARA_GALLERY`.
pub const API: u32 = 2;

/// The `.plugin` key that holds the API version (`X-Niri-Shell-API`).
pub const API_KEY: &str = "Niri-Shell-API";

/// The gallery's program name. `nirikara_core::enable_fake()` sets it, before it loads plugins.
pub const GALLERY: &str = "nirikara-gallery";

/// True in the gallery: show fake data, and run no service.
pub fn is_gallery() -> bool {
    glib::prgname().as_deref() == Some(GALLERY)
}

/// The extension points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Point {
    StatusIcon,
    /// In the shared top-left wing.
    LeftWingItem,
    /// In the shared top-right wing, next to the tray.
    RightWingItem,
    IslandPage,
    QuickTile,
    /// Under the month grid of the calendar page.
    CalendarItem,
    GalleryKnobs,
    Prefs,
}

impl Point {
    pub const ALL: [Point; 8] = [
        Point::StatusIcon,
        Point::LeftWingItem,
        Point::RightWingItem,
        Point::IslandPage,
        Point::QuickTile,
        Point::CalendarItem,
        Point::GalleryKnobs,
        Point::Prefs,
    ];

    pub fn type_name(self) -> &'static str {
        match self {
            Point::StatusIcon => "NirikaraStatusIcon",
            Point::LeftWingItem => "NirikaraLeftWingItem",
            Point::RightWingItem => "NirikaraRightWingItem",
            Point::IslandPage => "NirikaraIslandPage",
            Point::QuickTile => "NirikaraQuickTile",
            Point::CalendarItem => "NirikaraCalendarItem",
            Point::GalleryKnobs => "NirikaraGalleryKnobs",
            Point::Prefs => "NirikaraPrefs",
        }
    }

    /// The interface's type. `None` until the shell registered it.
    pub fn type_(self) -> Option<glib::Type> {
        let name = CString::new(self.type_name()).ok()?;
        // SAFETY: a plain lookup by name.
        let t = unsafe { gobject_ffi::g_type_from_name(name.as_ptr()) };
        (t != gobject_ffi::G_TYPE_INVALID).then(|| unsafe { from_glib(t) })
    }
}

/// The interface's C layout: `GtkWidget *(*create) (GObject *self)`.
#[repr(C)]
struct Iface {
    parent: gobject_ffi::GTypeInterface,
    create: Option<unsafe extern "C" fn(*mut gobject_ffi::GObject) -> *mut gtk::ffi::GtkWidget>,
}

/// Shell only: registers the interfaces, once.
pub fn register() {
    for p in Point::ALL {
        if p.type_().is_some() {
            continue;
        }
        let name = CString::new(p.type_name()).unwrap();
        // SAFETY: a plain interface type: its class is the Iface struct, and every
        // implementation is a GObject.
        unsafe {
            let info = gobject_ffi::GTypeInfo {
                class_size: std::mem::size_of::<Iface>() as u16,
                base_init: None,
                base_finalize: None,
                class_init: None,
                class_finalize: None,
                class_data: std::ptr::null(),
                instance_size: 0,
                n_preallocs: 0,
                instance_init: None,
                value_table: std::ptr::null(),
            };
            let t = gobject_ffi::g_type_register_static(gobject_ffi::G_TYPE_INTERFACE, name.as_ptr(), &info, 0);
            gobject_ffi::g_type_interface_add_prerequisite(t, gobject_ffi::G_TYPE_OBJECT);
        }
    }
}

/// Shell only: asks an extension object for a new widget.
pub fn create(point: Point, obj: &glib::Object) -> Option<gtk::Widget> {
    let iface_type = point.type_()?;
    if !obj.type_().is_a(iface_type) {
        return None;
    }
    // SAFETY: obj implements the interface, so its class has the Iface vtable.
    unsafe {
        let class = (*obj.as_ptr()).g_type_instance.g_class;
        let iface = gobject_ffi::g_type_interface_peek(class as *mut c_void, iface_type.into_glib()) as *const Iface;
        let f = (*iface).create?;
        let w = f(obj.as_ptr());
        (!w.is_null()).then(|| from_glib_full(w))
    }
}

/// Plugin side, in Rust: an extension object for a point.
pub trait Extension: IsA<glib::Object> + glib::prelude::StaticType {
    /// A new widget, for one screen.
    fn create(&self) -> gtk::Widget;
}

unsafe extern "C" fn trampoline<T: Extension>(obj: *mut gobject_ffi::GObject) -> *mut gtk::ffi::GtkWidget {
    // SAFETY: the shell calls it only on objects of type T.
    let obj: glib::translate::Borrowed<glib::Object> = unsafe { from_glib_borrow(obj) };
    let Some(this) = obj.downcast_ref::<T>() else { return std::ptr::null_mut() };
    this.create().into_glib_ptr()
}

unsafe extern "C" fn init<T: Extension>(iface: *mut c_void, _data: *mut c_void) {
    // SAFETY: GLib passes the interface's vtable, which is an Iface.
    unsafe { (*(iface as *mut Iface)).create = Some(trampoline::<T>) };
}

#[link(name = "peas-2")]
unsafe extern "C" {
    fn peas_object_module_register_extension_type(module: *mut c_void, iface: glib::ffi::GType, impl_: glib::ffi::GType);
}

/// Plugin side, in Rust: call it from `peas_register_types` for each point the
/// plugin implements. `T` is the plugin's GObject type.
///
/// # Safety
/// `module` must be the `PeasObjectModule` that libpeas gave to `peas_register_types`.
pub unsafe fn implement<T: Extension>(module: *mut c_void, point: Point) {
    let Some(iface) = point.type_() else {
        eprintln!("nirikara plugin: the shell has no {}", point.type_name());
        return;
    };
    // The plugin has its own copy of gtk-rs, which must learn that the shell
    // already started GTK. SAFETY: libpeas loads plugins on the main thread.
    unsafe { gtk::set_initialized() };
    let t = T::static_type();
    // SAFETY: before any object of T exists, so its class is not built yet.
    unsafe {
        if !t.is_a(iface) {
            let info = gobject_ffi::GInterfaceInfo {
                interface_init: Some(init::<T>),
                interface_finalize: None,
                interface_data: std::ptr::null_mut(),
            };
            gobject_ffi::g_type_add_interface_static(t.into_glib(), iface.into_glib(), &info);
        }
        peas_object_module_register_extension_type(module, iface.into_glib(), t.into_glib());
    }
}

/// A quick-settings tile, built like the shell's own, so it gets the same style:
/// a `tile` box with a button (icon, title, subtitle). When it is on, add
/// libadwaita's `suggested-action` class to `button`.
pub struct Tile {
    pub root: gtk::Box,
    pub button: gtk::Button,
    pub icon: gtk::Image,
    pub title: gtk::Label,
    pub subtitle: gtk::Label,
}

impl Tile {
    pub fn new(icon: &str, title: &str) -> Self {
        let icon = gtk::Image::from_icon_name(icon);
        let title = gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build();
        let subtitle = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["caption", "dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(12)
            .build();
        let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        texts.append(&title);
        texts.append(&subtitle);
        let content = gtk::Box::builder().spacing(10).build();
        content.append(&icon);
        content.append(&texts);
        let button = gtk::Button::builder().child(&content).hexpand(true).build();
        let root = gtk::Box::builder().css_classes(["tile"]).hexpand(true).build();
        root.append(&button);
        Self { root, button, icon, title, subtitle }
    }
}

/// A plugin's own options, in the shell's config file, in its own table:
/// `[plugins.<module>]` in `~/.config/nirikara/config.toml`. The settings app
/// writes them (through the plugin's `NirikaraPrefs` page); the shell's copy of the
/// plugin [`watch`](options::watch)es the file. In the gallery they live in a file
/// of the session's runtime folder, so the gallery never changes the real config.
pub mod options {
    use gtk::gio;
    use gtk::glib;
    use gtk::prelude::*;
    use std::path::{Path, PathBuf};

    fn path() -> PathBuf {
        match super::is_gallery() {
            true => glib::user_runtime_dir().join("nirikara-gallery").join("plugins.toml"),
            false => glib::user_config_dir().join("nirikara").join("config.toml"),
        }
    }

    /// The whole file. `Err` when it exists but does not parse: then nothing is
    /// written, so a broken file is never replaced by one with only our table.
    fn load(path: &Path) -> Result<toml::Table, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => text.parse().map_err(|e: toml::de::Error| e.to_string()),
            Err(_) => Ok(toml::Table::new()),
        }
    }

    /// The value of `key` as text, or `None` when it is not set.
    pub fn get(module: &str, key: &str) -> Option<String> {
        value(module, key)?.as_str().map(str::to_string)
    }

    /// The value of `key` as it is in the file (a list, a table…), or `None` when it is not set.
    pub fn value(module: &str, key: &str) -> Option<toml::Value> {
        value_in(&path(), module, key)
    }

    pub(crate) fn value_in(path: &Path, module: &str, key: &str) -> Option<toml::Value> {
        let all = load(path).ok()?;
        all.get("plugins")?.get(module)?.get(key).cloned()
    }

    /// Saves `key`. `value` is text, or any TOML value, such as a list of tables.
    pub fn set(module: &str, key: &str, value: impl Into<toml::Value>) {
        set_in(&path(), module, key, value.into());
    }

    pub(crate) fn set_in(path: &Path, module: &str, key: &str, value: toml::Value) {
        let saved = load(path).and_then(|mut all| {
            let table = |v: &mut toml::Value| v.as_table_mut().map(|_| ()).ok_or("not a table".to_string());
            let plugins = all.entry("plugins").or_insert_with(|| toml::Table::new().into());
            table(plugins)?;
            let mine = plugins.as_table_mut().unwrap().entry(module).or_insert_with(|| toml::Table::new().into());
            table(mine)?;
            mine.as_table_mut().unwrap().insert(key.into(), value);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            // Write then rename, like the shell, so no one reads a half-written file.
            let tmp = path.with_extension("toml.tmp");
            std::fs::write(&tmp, toml::to_string_pretty(&all).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, path).map_err(|e| e.to_string())
        });
        if let Err(e) = saved {
            eprintln!("{module}: cannot save option {key}: {e}");
        }
    }

    /// Calls `f` when the file changes. Keep the monitor: dropping it stops the calls.
    pub fn watch(f: impl Fn() + 'static) -> Option<gio::FileMonitor> {
        let path = path();
        // inotify needs the folder to exist to see the file appear.
        let _ = path.parent().map(std::fs::create_dir_all);
        let monitor = gio::File::for_path(path).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok()?;
        monitor.connect_changed(move |_, _, _, _| f());
        Some(monitor)
    }
}

/// Starts apps each in its own systemd scope, like GNOME does. A child of the
/// shell would otherwise stay in the shell's service: its memory would count as
/// the shell's, and restarting the shell would close it.
pub mod launch {
    use gtk::prelude::*;
    use gtk::{gdk, gio, glib};

    /// Starts `app`. Errors are printed.
    pub fn app(app: &gio::AppInfo) {
        files(app, &[]);
    }

    /// Starts `app` with files to open.
    pub fn files(app: &gio::AppInfo, files: &[gio::File]) {
        let ctx = gdk::Display::default().map(|d| d.app_launch_context().upcast::<gio::AppLaunchContext>());
        if let Some(ctx) = &ctx {
            ctx.connect_launched(|_, info, data| {
                // D-Bus activated apps give no pid: the bus already runs them in a scope.
                let pid = glib::VariantDict::new(Some(data)).lookup::<i32>("pid").ok().flatten();
                if let Some(pid) = pid {
                    to_scope(pid, &info.id().unwrap_or_default());
                }
            });
        }
        if let Err(e) = app.launch(files, ctx.as_ref()) {
            eprintln!("launch {}: {e}", app.name());
        }
    }

    /// Starts a command (argv).
    pub fn command(argv: &[&str]) {
        let argv: Vec<std::path::PathBuf> = argv.iter().map(Into::into).collect();
        let argv: Vec<&std::path::Path> = argv.iter().map(|p| p.as_path()).collect();
        // The shell's environment: an empty list would start it with none at all.
        let env = glib::environ();
        let env: Vec<&std::path::Path> = env.iter().map(std::path::Path::new).collect();
        match glib::spawn_async(None::<&str>, &argv, &env, glib::SpawnFlags::SEARCH_PATH | glib::SpawnFlags::DO_NOT_REAP_CHILD, None) {
            Ok(pid) => {
                glib::child_watch_add_local(pid, |_, _| {}); // reaps it
                to_scope(pid.0, &argv[0].to_string_lossy());
            }
            Err(e) => eprintln!("launch {}: {e}", argv[0].display()),
        }
    }

    /// Opens the settings app, on a module's page if given (a plugin's is
    /// `plugin.<name>`). Prefers the settings binary next to the shell's own:
    /// `~/.local/bin` is not always on the session's PATH.
    pub fn settings(module: Option<&str>) {
        let sibling = std::env::current_exe().ok().map(|p| p.with_file_name("nirikara-settings"));
        let exe = match sibling.filter(|p| p.exists()) {
            Some(p) => p.to_string_lossy().to_string(),
            None => "nirikara-settings".to_string(),
        };
        let mut argv = vec![exe.as_str()];
        if let Some(m) = module {
            argv.extend(["--module", m]);
        }
        command(&argv);
    }

    /// The scope's name, from the app's id: `app-nirikara-<id>-<pid>.scope`.
    pub(crate) fn unit(id: &str, pid: i32) -> String {
        let id = id.rsplit('/').next().unwrap_or(id).trim_end_matches(".desktop");
        let id: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.:".contains(c) { c } else { '_' }).collect();
        format!("app-nirikara-{id}-{pid}.scope")
    }

    fn to_scope(pid: i32, id: &str) {
        let unit = unit(id, pid);
        glib::spawn_future_local(async move {
            let props = [
                ("PIDs", vec![pid as u32].to_variant()),
                ("Slice", "app.slice".to_variant()),
                ("CollectMode", "inactive-or-failed".to_variant()),
            ];
            let props: Vec<(&str, glib::Variant)> = props.into_iter().collect();
            let args = (unit.as_str(), "fail", props, Vec::<(String, Vec<(String, glib::Variant)>)>::new()).to_variant();
            let reply = match gio::bus_get_future(gio::BusType::Session).await {
                Ok(bus) => bus
                    .call_future(Some("org.freedesktop.systemd1"), "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager", "StartTransientUnit", Some(&args), None, gio::DBusCallFlags::NONE, 2000)
                    .await
                    .map(|_| ()),
                Err(e) => Err(e),
            };
            // Without a systemd user session (a nested test session), it stays a child.
            if let Err(e) = reply {
                eprintln!("launch: no scope for {unit}: {e}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::options;

    #[test]
    fn scope_names_are_valid_units() {
        assert_eq!(super::launch::unit("org.gnome.Nautilus.desktop", 42), "app-nirikara-org.gnome.Nautilus-42.scope");
        assert_eq!(super::launch::unit("/usr/bin/nirikara-settings", 7), "app-nirikara-nirikara-settings-7.scope");
        assert_eq!(super::launch::unit("my app+x", 1), "app-nirikara-my_app_x-1.scope");
    }

    /// The shell skips a plugin with another version, with only a line in the log.
    #[test]
    fn bundled_plugins_use_this_api() {
        let line = format!("X-{}={}", super::API_KEY, super::API);
        let plugins = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins");
        for dir in std::fs::read_dir(plugins).unwrap() {
            let dir = dir.unwrap().path();
            let file = dir.join(dir.file_name().unwrap()).with_extension("plugin");
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(text.lines().any(|l| l == line), "{} needs {line}", file.display());
        }
    }

    #[test]
    fn options_keep_the_rest_of_the_config() {
        let dir = std::env::temp_dir().join(format!("nirikara-plugin-test-{}", std::process::id()));
        let file = dir.join("config.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "[clock]\nformat = \"%H:%M\"\n").unwrap();
        assert_eq!(options::value_in(&file, "phone", "island"), None);
        options::set_in(&file, "phone", "island", "always".into());
        assert_eq!(options::value_in(&file, "phone", "island"), Some("always".into()));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("[clock]\nformat = \"%H:%M\""), "{text}");
        assert!(text.contains("[plugins.phone]\nisland = \"always\""), "{text}");
        // A list of tables comes back as it went in.
        let list: toml::Value = toml::from_str::<toml::Table>("a = [{ name = \"x\" }]").unwrap()["a"].clone();
        options::set_in(&file, "phone", "list", list.clone());
        assert_eq!(options::value_in(&file, "phone", "list"), Some(list));
        // A broken file is never replaced.
        std::fs::write(&file, "[clock\n").unwrap();
        options::set_in(&file, "phone", "island", "never".into());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[clock\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
