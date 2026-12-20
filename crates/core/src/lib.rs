//! The shell's framework, shared by the shell, the settings app and the gallery:
//! the island and wings hosts, the module API, and the services every
//! feature needs (niri, dark style). Features live in `nirikara-modules`.
//! Everything runs on the GLib main loop, except niri, which reads in its own thread.

pub mod appearance;
pub mod auth;
pub mod autohide;
pub mod cmd;
pub mod dbus;
pub mod display;
mod focus;
mod fullscreen;
pub mod island;
pub mod knobs;
pub mod layer;
pub mod module;
pub mod niri;
mod observable;
pub mod prefs;
pub mod scope;
pub mod shell;
pub mod style;
pub mod widgets;
pub mod wings;

pub use module::{Ctx, Module, Registry};
pub use observable::Observable;
pub use scope::{Scope, on_drop, spawn};
pub use shell::Shell;
/// Fake mode, for the gallery: services touch nothing on the system.
/// They start empty, and setters only update their state.
/// It sets the program name that plugins read, so the shell and plugins agree.
/// Call it at the start of `main`, before GTK starts. Tests must not call it.
pub fn enable_fake() {
    // GLib keeps one program name per process, behind a lock, so plugin .so files see it, and no unsafe is needed.
    gtk::glib::set_prgname(Some(nirikara_plugin::GALLERY));
}

pub fn is_fake() -> bool {
    nirikara_plugin::is_gallery()
}
