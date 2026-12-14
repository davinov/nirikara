//! The wallpaper: an image and a color from the `[background]` config.
//! Two layer windows per screen (the desktop, and a blurred copy for
//! niri's overview), and a Background tab in the settings app.

mod generative;
mod generative_prefs;
mod layer;
mod offload;
mod prefs;
mod raw;
mod shader;

pub use layer::{Background, Look};

use gtk::{gdk, glib};
use gtk::prelude::*;
use nirikara_core::prefs::Prefs;
use nirikara_core::{Module, Observable, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "background", title: "Background", icon: "preferences-desktop-wallpaper-symbolic", description: "The wallpaper: an image, a color or a generated background.", start, prefs };

/// A GNOME wallpaper for the gallery, when one is installed.
const GALLERY_WALLPAPER: &str = "/usr/share/backgrounds/gnome/adwaita-l.jxl";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if nirikara_core::is_fake() && std::path::Path::new(GALLERY_WALLPAPER).exists() {
        let mut c = shell.config.get();
        c.background.image = GALLERY_WALLPAPER.into();
        shell.config.update(c);
    }
    let bg = Background::new(&shell.config, &shell.appearance.dark);
    watch_pause(shell, &bg);
    let app = shell.app.clone();
    let b = bg.clone();
    let config = shell.config.clone();
    reg.screen_windows(move |monitor| {
        let windows = vec![b.window(&app, monitor, false), b.window(&app, monitor, true)];
        let c = config.get().background;
        fade_in(&windows, &b.look, c.mode == nirikara_config::Mode::Image && !c.image.is_empty());
        windows
    });
    reg.stage_background(move || bg.widget());
}

/// Keeps `bg.pause` up to date: power-saver mode, the overview, and the
/// screens a window covers whole (a fullscreen window, or one as big as the screen).
fn watch_pause(shell: &Rc<Shell>, bg: &Rc<Background>) {
    let profiles = crate::power_profiles::PowerProfiles::new();
    let pause = bg.pause.clone();
    profiles.active.subscribe(move |p| pause.borrow_mut().power_saver = p.as_deref() == Some("power-saver"));
    // Kept alive by the subscription: the service stops with the module.
    let _keep = profiles.clone();
    let pause = bg.pause.clone();
    shell.niri.state.subscribe(move |s| {
        let _ = &_keep;
        let monitors = gdk::Display::default().map(|d| d.monitors());
        let size = |connector: &str| {
            let m = monitors.as_ref()?;
            (0..m.n_items()).filter_map(|i| m.item(i).and_downcast::<gdk::Monitor>()).find(|m| m.connector().as_deref() == Some(connector)).map(|m| m.geometry())
        };
        let covered = s
            .workspaces
            .iter()
            .filter(|w| w.is_active)
            .filter_map(|w| {
                let output = w.output.as_deref()?;
                let win = s.windows.iter().find(|x| Some(x.id) == w.active_window_id)?;
                let screen = size(output)?;
                // A pixel of slack: niri sizes in fractional logical pixels.
                let whole = win.size.0 + 1.0 >= f64::from(screen.width()) && win.size.1 + 1.0 >= f64::from(screen.height());
                whole.then(|| output.to_string())
            })
            .collect();
        let mut p = pause.borrow_mut();
        p.overview = s.overview;
        p.covered = covered;
    });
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
