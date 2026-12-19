//! The shell's framework, shared by the shell, the settings app and the gallery:
//! the island and wings hosts, the module API, and the services every
//! feature needs (niri, dark style). Features live in `nirikara-modules`.
//! Everything runs on the GLib main loop, except niri, which reads in its own thread.

pub mod appearance;
pub mod auth;
pub mod autohide;
pub mod cmd;
pub mod dbus;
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
/// Call it before the shell starts, while no other thread runs.
/// It sets the env var that plugins read, so the shell and plugins agree.
pub fn enable_fake() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: called at start, before other threads; tests call it through `Once`.
    ONCE.call_once(|| unsafe { std::env::set_var(nirikara_plugin::GALLERY_ENV, "1") });
}

pub fn is_fake() -> bool {
    nirikara_plugin::is_gallery()
}
