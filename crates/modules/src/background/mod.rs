//! The wallpaper: an image and a color from the `[background]` config.
//! Two layer windows per screen (the desktop, and a blurred copy for
//! niri's overview), and a Background tab in the settings app.

mod generative;
mod generative_prefs;
mod layer;
mod prefs;
mod shader;

pub use layer::{Background, Look};

use gtk::glib;
use gtk::prelude::*;
use niri_shell_core::prefs::Prefs;
use niri_shell_core::{Module, Observable, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "background", title: "Background", icon: "preferences-desktop-wallpaper-symbolic", description: "The wallpaper: an image, a color or a generated background.", start, prefs };

/// A GNOME wallpaper for the gallery, when one is installed.
const GALLERY_WALLPAPER: &str = "/usr/share/backgrounds/gnome/adwaita-l.jxl";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if niri_shell_core::is_fake() && std::path::Path::new(GALLERY_WALLPAPER).exists() {
        let mut c = shell.config.get();
        c.background.image = GALLERY_WALLPAPER.into();
        shell.config.update(c);
    }
    let bg = Background::new(&shell.config);
    let app = shell.app.clone();
    let b = bg.clone();
    let config = shell.config.clone();
    reg.screen_windows(move |monitor| {
        let windows = vec![b.window(&app, monitor, false), b.window(&app, monitor, true)];
        let c = config.get().background;
        fade_in(&windows, &b.look, c.mode == niri_shell_config::Mode::Image && !c.image.is_empty());
        windows
    });
    reg.stage_background(move || bg.widget());
}

/// The windows stay clear until the image is loaded (at most 1.5 s),
/// then fade in from niri's own backdrop. So the color alone never flashes.
fn fade_in(windows: &[gtk::Window], look: &Observable<Look>, has_image: bool) {
    windows.iter().for_each(|w| w.set_opacity(0.0));
    let windows: Vec<_> = windows.iter().map(|w| w.downgrade()).collect();
    let show = Rc::new(move || {
        for w in windows.iter().filter_map(|w| w.upgrade()).filter(|w| w.opacity() == 0.0) {
            w.set_opacity(1.0);
            w.add_css_class("intro-fade");
        }
    });
    if !has_image {
        return show();
    }
    let s = show.clone();
    look.subscribe(move |l| {
        if l.texture.is_some() {
            s()
        }
    });
    glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || show());
}

fn prefs(p: &mut Prefs) {
    let page = prefs::page(&p.config, &p.edit);
    p.page("background", "Background", "preferences-desktop-wallpaper-symbolic", page);
}
