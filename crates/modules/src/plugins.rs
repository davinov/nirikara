//! Plugins: modules loaded from files with libpeas. Each plugin found is a module
//! of its own (id `plugin.<name>`), so it turns on and off like the others. While
//! it is on, the shell holds one object per extension point it provides, and asks
//! each for a widget per screen (see the `nirikara-plugin` crate).

use gtk::gio::prelude::*;
use gtk::glib::{self, translate::*};
use nirikara_plugin::{self as api, Point};
use nirikara_core::layer::Side;
use nirikara_core::{Module, Registry, Shell};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::rc::Rc;

#[link(name = "peas-2")]
unsafe extern "C" {
    fn peas_engine_get_default() -> *mut c_void;
    fn peas_engine_add_search_path(engine: *mut c_void, module_dir: *const c_char, data_dir: *const c_char);
    fn peas_engine_load_plugin(engine: *mut c_void, info: *mut c_void) -> glib::ffi::gboolean;
    fn peas_engine_provides_extension(engine: *mut c_void, info: *mut c_void, t: glib::ffi::GType) -> glib::ffi::gboolean;
    fn peas_engine_create_extension_with_properties(
        engine: *mut c_void,
        info: *mut c_void,
        t: glib::ffi::GType,
        n: u32,
        names: *const *const c_char,
        values: *const glib::gobject_ffi::GValue,
    ) -> *mut glib::gobject_ffi::GObject;
    fn peas_plugin_info_get_module_name(info: *mut c_void) -> *const c_char;
    fn peas_plugin_info_get_name(info: *mut c_void) -> *const c_char;
    fn peas_plugin_info_get_description(info: *mut c_void) -> *const c_char;
    fn peas_plugin_info_get_icon_name(info: *mut c_void) -> *const c_char;
    fn peas_plugin_info_get_data_dir(info: *mut c_void) -> *const c_char;
    fn peas_plugin_info_get_external_data(info: *mut c_void, key: *const c_char) -> *const c_char;
}

thread_local! {
    /// The plugins found, by module id: their info (a PeasPluginInfo), title and icon.
    static FOUND: RefCell<HashMap<&'static str, (glib::Object, &'static str, &'static str)>> = RefCell::default();
}

/// Where plugins live: `$NIRIKARA_PLUGINS` (for development), the user's
/// folder, then the system's. A plugin is a folder with its `.plugin` file and library.
fn search_paths() -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::env::var("NIRIKARA_PLUGINS")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    if cfg!(debug_assertions) {
        paths.extend(dev_plugins());
    }
    paths.push(user_dir());
    paths.push("/usr/lib/nirikara/plugins".into());
    paths
}

/// The user's plugin folder, where install.sh puts them.
pub fn user_dir() -> std::path::PathBuf {
    glib::user_data_dir().join("nirikara/plugins")
}

/// Debug builds (`cargo run`): the repository's plugins, built next to the binary,
/// so they win over older installed copies. libpeas wants the `.plugin` file and
/// the library in one folder, so this links both, and the plugin's icons (SVG
/// files next to its `.plugin`), into `<target>/dev-plugins/<name>/`.
fn dev_plugins() -> Option<std::path::PathBuf> {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)?;
    let bin = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let out = bin.join("dev-plugins");
    for entry in std::fs::read_dir(repo.join("plugins")).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (info, lib) = (entry.path().join(format!("{name}.plugin")), bin.join(format!("lib{name}.so")));
        if !info.exists() || !lib.exists() {
            continue;
        }
        let dir = out.join(&name);
        let _ = std::fs::create_dir_all(&dir);
        let icons = std::fs::read_dir(entry.path()).into_iter().flatten().flatten().map(|e| e.path());
        let icons = icons.filter(|p| p.extension().is_some_and(|e| e == "svg"));
        let icons = icons.filter_map(|p| Some((p.clone(), p.file_name()?.to_string_lossy().into_owned())));
        let files = [(info, format!("{name}.plugin")), (lib, format!("lib{name}.so"))].into_iter().chain(icons);
        for (from, to) in files {
            let link = dir.join(to);
            let _ = std::fs::remove_file(&link);
            if let Err(e) = std::os::unix::fs::symlink(&from, &link) {
                eprintln!("plugins: cannot link {}: {e}", link.display());
            }
        }
    }
    Some(out)
}

fn engine() -> *mut c_void {
    // SAFETY: the default engine lives as long as the process.
    unsafe { peas_engine_get_default() }
}

fn text(p: *const c_char) -> Option<String> {
    // SAFETY: libpeas returns NULL or a string it owns.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

/// Every plugin found, as modules. Reads only the `.plugin` files: nothing is
/// loaded until the module starts. Plugins for another API version are skipped.
pub fn all() -> Vec<Module> {
    api::register();
    let engine = engine();
    for p in search_paths() {
        if let Ok(dir) = CString::new(p.to_string_lossy().as_bytes()) {
            // SAFETY: both strings live through the call.
            unsafe { peas_engine_add_search_path(engine, dir.as_ptr(), dir.as_ptr()) };
        }
    }
    // SAFETY: the engine is a GObject that implements GListModel.
    let list: gtk::gio::ListModel = unsafe { from_glib_none(engine as *mut gtk::gio::ffi::GListModel) };
    let key = CString::new(api::API_KEY).unwrap();
    let mut modules = Vec::new();
    for info in list.iter::<glib::Object>().flatten() {
        let ptr = info.as_ptr() as *mut c_void;
        // SAFETY: ptr is a PeasPluginInfo, alive while `info` is.
        let (name, title, description, version, icon, dir) = unsafe {
            (
                text(peas_plugin_info_get_module_name(ptr)),
                text(peas_plugin_info_get_name(ptr)),
                text(peas_plugin_info_get_description(ptr)),
                text(peas_plugin_info_get_external_data(ptr, key.as_ptr())),
                text(peas_plugin_info_get_icon_name(ptr)),
                text(peas_plugin_info_get_data_dir(ptr)),
            )
        };
        let Some(name) = name else { continue };
        if version.as_deref() != Some(&api::API.to_string()) {
            eprintln!("plugin {name}: wants API {version:?}, the shell has {}", api::API);
            continue;
        }
        // Leaked once per plugin found: modules have static names.
        let id: &'static str = Box::leak(format!("plugin.{name}").into_boxed_str());
        let title: &'static str = Box::leak(title.unwrap_or(name).into_boxed_str());
        let description: &'static str = Box::leak(description.unwrap_or_default().into_boxed_str());
        // The `Icon=` key: a theme icon, or an SVG next to the `.plugin` file.
        let icon: &'static str = Box::leak(icon.unwrap_or_else(|| "application-x-addon-symbolic".into()).into_boxed_str());
        if let (Some(dir), Some(display)) = (dir, gtk::gdk::Display::default()) {
            gtk::IconTheme::for_display(&display).add_search_path(dir);
        }
        FOUND.with(|f| f.borrow_mut().insert(id, (info, title, icon)));
        modules.push(Module { id, title, icon, description, start, prefs });
    }
    modules
}

/// Loads the plugin (once), and returns its object for `point`, if it has one.
fn extension(id: &str, point: Point) -> Option<glib::Object> {
    let (info, ..) = FOUND.with(|f| f.borrow().get(id).cloned())?;
    let (engine, ptr, t) = (engine(), info.as_ptr() as *mut c_void, point.type_()?);
    // SAFETY: ptr is the plugin's PeasPluginInfo, from this engine; the engine
    // returns a new object (transfer full) or NULL.
    unsafe {
        if peas_engine_load_plugin(engine, ptr) == 0 {
            eprintln!("{id}: cannot load");
            return None;
        }
        if peas_engine_provides_extension(engine, ptr, t.into_glib()) == 0 {
            return None;
        }
        let o = peas_engine_create_extension_with_properties(engine, ptr, t.into_glib(), 0, std::ptr::null(), std::ptr::null());
        (!o.is_null()).then(|| from_glib_full(o))
    }
}

/// The settings app: the plugin's own page. The app adds the plugin's
/// description on top, like on the shell's own pages.
fn prefs(p: &mut nirikara_core::prefs::Prefs) {
    let Some(widget) = extension(p.module, Point::Prefs).and_then(|obj| api::create(Point::Prefs, &obj)) else { return };
    let Ok(page) = widget.downcast::<adw::PreferencesPage>() else {
        return eprintln!("{}: its settings are not an AdwPreferencesPage", p.module);
    };
    let Some((_, title, icon)) = FOUND.with(|f| f.borrow().get(p.module).cloned()) else { return };
    p.page(p.module, title, icon, page);
}

/// Loads the plugin (once), then creates its extension objects. They live in the
/// module's registry, so turning the module off drops them.
/// shortcut: a native plugin stays loaded once off (GLib can't unload its types); only its objects go.
fn start(_shell: &Rc<Shell>, reg: &mut Registry) {
    let Some((info, title, _)) = FOUND.with(|f| f.borrow().get(reg.module()).cloned()) else { return };
    let (engine, ptr) = (engine(), info.as_ptr() as *mut c_void);
    // SAFETY: ptr is the plugin's PeasPluginInfo, from this engine.
    if unsafe { peas_engine_load_plugin(engine, ptr) } == 0 {
        eprintln!("{}: cannot load", reg.module());
        return;
    }
    // Every object first: the status icon depends on whether there is a page.
    let mut objects = Vec::new();
    for point in Point::ALL {
        let Some(t) = point.type_() else { continue };
        // The settings app makes the Prefs page (see `prefs`).
        if point == Point::Prefs || point == Point::GalleryKnobs && !api::is_gallery() {
            continue;
        }
        // SAFETY: the engine returns a new object (transfer full) or NULL.
        let obj: Option<glib::Object> = unsafe {
            if peas_engine_provides_extension(engine, ptr, t.into_glib()) == 0 {
                continue;
            }
            let o = peas_engine_create_extension_with_properties(engine, ptr, t.into_glib(), 0, std::ptr::null(), std::ptr::null());
            (!o.is_null()).then(|| from_glib_full(o))
        };
        objects.extend(obj.map(|o| (point, o)));
    }
    let page = reg.module();
    let has_page = objects.iter().any(|(p, _)| *p == Point::IslandPage);
    for (point, obj) in objects {
        if point == Point::GalleryKnobs {
            if let Some(row) = api::create(point, &obj) {
                reg.gallery_row("hardware", "", &row);
            }
            // Kept while the module runs, like the other objects.
            nirikara_core::on_drop(move || drop(obj));
            continue;
        }
        if point == Point::CalendarItem {
            let item: crate::notifications::CalendarItem =
                Rc::new(move || api::create(point, &obj).unwrap_or_else(|| gtk::Box::default().into()));
            let items = crate::notifications::CALENDAR_ITEMS.with(|i| i.clone());
            let mut list = items.get();
            list.push((page, item));
            items.set(list);
            nirikara_core::on_drop(move || {
                let mut list = items.get();
                list.retain(|(m, _)| *m != page);
                items.set(list);
            });
            reg.gallery_story(title, |i| i.show("calendar"));
            continue;
        }
        let make = move |_: &nirikara_core::Ctx| api::create(point, &obj).unwrap_or_else(|| gtk::Box::default().into());
        match point {
            // Between the clock and the shell's own icons: the battery stays last.
            Point::StatusIcon => reg.status_zone(has_page.then_some(page), make),
            Point::IslandPage => {
                reg.page(page, true, move |ctx| nirikara_core::module::Page {
                    widget: make(ctx),
                    on_show: None,
                    on_hide: None,
                });
                // The gallery lists the page with the shell's own pages.
                reg.gallery_story(title, move |i| i.show(page));
            }
            Point::QuickTile => reg.quick_tile(make),
            Point::LeftWingItem => reg.wing_item(Side::TopLeft, make),
            Point::RightWingItem => reg.wing_item(Side::TopRight, make),
            Point::CalendarItem | Point::GalleryKnobs | Point::Prefs => unreachable!(),
        }
    }
}
