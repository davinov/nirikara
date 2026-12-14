//! The shell's framework, shared by the shell, the settings app and the gallery:
//! the island and wings hosts, the module API, and the services every
//! feature needs (niri, dark style). Features live in `nirikara-modules`.
//! Everything runs on the GLib main loop, except niri, which reads in its own thread.

pub mod appearance;
pub mod auth;
pub mod autohide;
mod bar;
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
use std::sync::atomic::{AtomicBool, Ordering};

static FAKE: AtomicBool = AtomicBool::new(false);

/// Fake mode, for the gallery: services touch nothing on the system.
/// They start empty, and setters only update their state.
/// Call it before the shell starts.
pub fn enable_fake() {
    FAKE.store(true, Ordering::Relaxed);
}

pub fn is_fake() -> bool {
    FAKE.load(Ordering::Relaxed)
}
