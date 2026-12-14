//! The shell's features, one folder each. A module starts its service and
//! registers its pieces: status icon, quick settings tile, island page,
//! wing, settings rows, gallery knobs and stories.

pub mod background;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
pub mod capture;
pub mod clipboard;
pub mod dark_style;
pub mod drives;
pub mod events;
mod gl;
pub use gl::gpu_name;
pub mod glow;
pub mod keyboard;
pub mod launcher;
pub mod lock;
pub mod media;
pub mod monitor;
pub mod network;
pub mod notifications;
pub mod polkit;
pub mod power;
pub mod plugins;
pub mod power_profiles;
pub mod privacy;
pub mod sound;
pub mod tray;
pub mod workspaces;
pub mod dock;

use nirikara_core::Module;

/// The built-in modules, then the plugins found on this machine.
pub fn with_plugins() -> Vec<Module> {
    let mut all = all();
    all.extend(plugins::all());
    all
}

/// Every built-in module, in the order their pieces appear.
pub fn all() -> Vec<Module> {
    vec![
        // First: its icons come before the other status icons.
        privacy::MODULE,
        network::MODULE,
        bluetooth::MODULE,
        sound::MODULE,
        brightness::MODULE,
        power_profiles::MODULE,
        dark_style::MODULE,
        // Before media: its island button comes first.
        launcher::MODULE,
        media::MODULE,
        notifications::MODULE,
        events::MODULE,
        clipboard::MODULE,
        capture::MODULE,
        monitor::MODULE,
        power::MODULE,
        lock::MODULE,
        polkit::MODULE,
        drives::MODULE,
        // After the other modules with a status icon: the battery is the last icon.
        battery::MODULE,
        workspaces::MODULE,
        // After workspaces: its gallery resets the fake niri state.
        keyboard::MODULE,
        dock::MODULE,
        tray::MODULE,
        background::MODULE,
        glow::MODULE,
    ]
}
