//! The plugin API: GObject interfaces with a C ABI, so a plugin does not need the
//! shell's compiler or crate versions, only the same [`API`] version.
//!
//! A plugin is a libpeas module. Its `.plugin` file says `X-Niri-Shell-API=1`. Its
//! library exports `peas_register_types`, which registers one GObject type per
//! extension point it implements. The shell creates one object per extension point
//! while the plugin is on, and drops it when it turns off: an object's life is the
//! plugin's life, so a service starts in `constructed` and stops in `dispose`.
//!
//! Extension points (each one is an interface with one method, `create`, which
//! returns a new widget, transfer full; it is called once per screen):
//! - `NirikaraStatusIcon`: an icon in the island, next to the others. A click
//!   opens quick settings, or the plugin's island page when it has one.
//! - `NirikaraIslandPage`: a page in the island (380 px wide), opened by a click
//!   on the plugin's status icon. It is also an app action named after the plugin's
//!   module (`plugin.<name>`): activate it again to close the page.
//! - `NirikaraQuickTile`: a tile in quick settings.
//! - `NirikaraGalleryKnobs`: rows for the gallery's Hardware tab, which set the
//!   plugin's fake state. Created once, and only in the gallery.
//!
//! In the gallery ([`is_gallery`]), a plugin must not touch the system: it shows
//! fake data instead of running its service.
//!
//! The shell registers the interfaces ([`register`]); a plugin finds them by name.

use gtk::glib::{self, gobject_ffi, translate::*};
use gtk::prelude::*;
use std::ffi::{CString, c_void};

/// Bumped when an interface changes. The shell loads only plugins with its version.
pub const API: u32 = 1;

/// The `.plugin` key that holds the API version (`X-Niri-Shell-API`).
pub const API_KEY: &str = "Niri-Shell-API";

/// Set by the gallery before it loads plugins.
pub const GALLERY_ENV: &str = "NIRIKARA_GALLERY";

/// True in the gallery: show fake data, and run no service.
pub fn is_gallery() -> bool {
    std::env::var_os(GALLERY_ENV).is_some()
}

/// The extension points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Point {
    StatusIcon,
    IslandPage,
    QuickTile,
    GalleryKnobs,
}

impl Point {
    pub const ALL: [Point; 4] = [Point::StatusIcon, Point::IslandPage, Point::QuickTile, Point::GalleryKnobs];

    pub fn type_name(self) -> &'static str {
        match self {
            Point::StatusIcon => "NirikaraStatusIcon",
            Point::IslandPage => "NirikaraIslandPage",
            Point::QuickTile => "NirikaraQuickTile",
            Point::GalleryKnobs => "NirikaraGalleryKnobs",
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
/// a `tile` box with a button (icon, title, subtitle). Add the `active` class to
/// `root` when it is on.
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
            .css_classes(["subtitle"])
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
