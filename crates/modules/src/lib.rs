//! The shell's features, one folder each. A module starts its service and
//! registers its pieces: status icon, quick settings tile, island page,
//! wing, settings rows, gallery knobs and stories.

pub mod accessibility;
pub mod background;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
pub mod screenshots;
pub mod security_key;
pub mod clipboard;
pub mod emoji;
pub mod dark_style;
pub mod drives;
pub mod events;
mod gl;
pub use gl::gpu_name;
pub mod glow;
pub mod kbd_backlight;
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
pub mod thunderbolt;
pub mod tray;
pub mod window_title;
pub mod workspaces;
pub mod dock;

use gtk::prelude::*;
use nirikara_core::{Ctx, Module};

/// True when `len` bytes hold a `w` x `h` image with `bpp` bytes per pixel and rows `stride` bytes apart.
/// Apps send these sizes over D-Bus. GTK returns NULL on bad ones, which crashes us, so check first.
pub(crate) fn pixels_fit(w: i32, h: i32, stride: i32, bpp: i32, len: usize) -> bool {
    let (Ok(w), Ok(h), Ok(stride), Ok(bpp)) =
        (usize::try_from(w), usize::try_from(h), usize::try_from(stride), usize::try_from(bpp))
    else {
        return false;
    };
    let Some(row) = w.checked_mul(bpp) else { return false };
    // The last row only needs `row` bytes, not a full stride.
    let need = stride.checked_mul(h.saturating_sub(1)).and_then(|n| n.checked_add(row));
    w > 0 && h > 0 && bpp > 0 && stride >= row && need.is_some_and(|n| len >= n)
}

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
        kbd_backlight::MODULE,
        power_profiles::MODULE,
        dark_style::MODULE,
        night_light::MODULE,
        accessibility::MODULE,
        // Before media: its island button comes first.
        launcher::MODULE,
        media::MODULE,
        notifications::MODULE,
        events::MODULE,
        clipboard::MODULE,
        emoji::MODULE,
        screenshots::MODULE,
        mirror::MODULE,
        // Before the other status zones: its icons come right after the clock.
        privacy::MODULE,
        monitor::MODULE,
        power::MODULE,
        lock::MODULE,
        polkit::MODULE,
        drives::MODULE,
        thunderbolt::MODULE,
        security_key::MODULE,
        // After the other modules with a status icon: the battery last.
        battery::MODULE,
        workspaces::MODULE,
        keyboard::MODULE,
        dock::MODULE,
        window_title::MODULE,
        tray::MODULE,
        background::MODULE,
        glow::MODULE,
    ]
}

#[cfg(test)]
mod tests {
    use super::pixels_fit;

    #[test]
    fn pixel_sizes() {
        assert!(pixels_fit(2, 2, 8, 4, 16));
        // The last row may stop right after its pixels.
        assert!(pixels_fit(2, 2, 10, 4, 18));
        assert!(!pixels_fit(2, 2, 10, 4, 17));
        assert!(!pixels_fit(0, 2, 8, 4, 16));
        assert!(!pixels_fit(2, 0, 8, 4, 16));
        assert!(!pixels_fit(-1, 2, 8, 4, 16));
        // Stride shorter than a row.
        assert!(!pixels_fit(100, 1, 1, 3, 1000));
        // The review's crash: no data at all.
        assert!(!pixels_fit(100, 1, 1, 3, 0));
        // Math that would wrap in i32.
        assert!(!pixels_fit(i32::MAX, i32::MAX, i32::MAX, 4, 64));
    }
}
