//! The shell's features, one folder each. A module starts its service and
//! registers its pieces: status icon, quick settings tile, island page,
//! wing, settings rows, gallery knobs and stories.

pub mod background;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
pub mod screenshots;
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
pub mod mirror;
pub mod monitor;
pub mod network;
pub mod night_light;
pub mod notifications;
pub mod polkit;
pub mod power;
pub mod plugins;
pub mod power_profiles;
pub mod privacy;
pub mod sound;
pub mod tray;
pub mod window_title;
pub mod workspaces;
pub mod dock;

use gtk::prelude::*;
use nirikara_core::{Ctx, Module};

/// Ends a quick settings page with a link to its GNOME Settings panel, like
/// GNOME Shell's menus: the island has the quick actions, GNOME Settings the rest.
fn with_settings_link(page: gtk::Box, ctx: &Ctx, label: &str, panel: &'static str) -> gtk::Widget {
    if nirikara_core::is_fake() || nirikara_core::cmd::has_gnome_settings() {
        let link = gtk::Button::builder()
            .child(&gtk::Label::builder().label(label).xalign(0.0).build())
            .css_classes(["flat"])
            .build();
        let c = ctx.clone();
        link.connect_clicked(move |_| {
            c.collapse();
            nirikara_core::cmd::open_gnome_settings(panel);
        });
        page.append(&link);
    }
    page.upcast()
}

/// The built-in modules, then the plugins found on this machine.
pub fn with_plugins() -> Vec<Module> {
    let mut all = all();
    all.extend(plugins::all());
    all
}

/// Every built-in module, in the order their pieces appear.
pub fn all() -> Vec<Module> {
    vec![
        network::MODULE,
        bluetooth::MODULE,
        sound::MODULE,
        brightness::MODULE,
        power_profiles::MODULE,
        dark_style::MODULE,
        night_light::MODULE,
        // Before media: its island button comes first.
        launcher::MODULE,
        media::MODULE,
        notifications::MODULE,
        events::MODULE,
        clipboard::MODULE,
        screenshots::MODULE,
        mirror::MODULE,
        // Before the other status zones: its icons come right after the clock.
        privacy::MODULE,
        monitor::MODULE,
        power::MODULE,
        lock::MODULE,
        polkit::MODULE,
        drives::MODULE,
        // After the other modules with a status icon: the battery last.
        battery::MODULE,
        workspaces::MODULE,
        // After workspaces: its gallery resets the fake niri state.
        keyboard::MODULE,
        dock::MODULE,
        // After the dock: its gallery gives a title to the dock's fake windows.
        window_title::MODULE,
        tray::MODULE,
        background::MODULE,
        glow::MODULE,
    ]
}
