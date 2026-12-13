//! The wallpaper: an image and a color from the `[background]` config.
//! Two layer windows per screen (the desktop, and a blurred copy for
//! niri's overview), and a Background tab in the settings app.

mod generative;
mod generative_prefs;
mod layer;
mod prefs;
mod shader;

pub use layer::{Background, Look};

use niri_shell_core::prefs::Prefs;
use niri_shell_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "background", title: "Background", start, prefs };

/// A GNOME wallpaper for the gallery, when one is installed.
const GALLERY_WALLPAPER: &str = "/usr/share/backgrounds/gnome/adwaita-l.jxl";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("background/style.css"));
    if niri_shell_core::is_fake() && std::path::Path::new(GALLERY_WALLPAPER).exists() {
        let mut c = shell.config.get();
        c.background.image = GALLERY_WALLPAPER.into();
        shell.config.update(c);
    }
    let bg = Background::new(&shell.config);
    let app = shell.app.clone();
    let b = bg.clone();
    reg.screen_windows(move |monitor| vec![b.window(&app, monitor, false), b.window(&app, monitor, true)]);
    reg.stage_background(move || bg.widget());
}

fn prefs(p: &mut Prefs) {
    let page = prefs::page(&p.config, &p.edit);
    p.page("background", "Background", "preferences-desktop-wallpaper-symbolic", page);
}
