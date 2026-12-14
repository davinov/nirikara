//! Fades the screens to black before they turn off, and back when they wake.
//! Black windows on niri's overlay layer. While locked, niri shows only the
//! lock screen: the lock fades itself (see `Locker::send`).

use adw::prelude::*;
use gtk::gdk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;

/// To black, in ms. Matches the lock's style.css. Input during it cancels.
pub const OUT_MS: u32 = 1500;
/// Back from black, in ms. Matches the lock's style.css.
const IN_MS: u32 = 400;

const NAMESPACE: &str = "nirikara-fade";

pub struct Fade {
    app: adw::Application,
    /// One black area per screen, while faded or fading.
    areas: RefCell<Vec<gtk::DrawingArea>>,
}

impl Fade {
    pub fn new(app: &adw::Application) -> Self {
        Self { app: app.clone(), areas: RefCell::default() }
    }

    pub fn to_black(&self) {
        if !self.areas.borrow().is_empty() {
            return;
        }
        let Some(display) = gdk::Display::default() else { return };
        for monitor in display.monitors().iter::<gdk::Monitor>().flatten() {
            let area = gtk::DrawingArea::builder().opacity(0.0).build();
            area.set_draw_func(|_, cr, _, _| {
                cr.set_source_rgb(0.0, 0.0, 0.0);
                let _ = cr.paint();
            });
            let w = window(&self.app, &monitor, &area);
            w.present();
            animate(&area, 1.0, OUT_MS, |_| {});
            self.areas.borrow_mut().push(area);
        }
    }

    /// Fades back from where the fade is, then closes the windows.
    pub fn back(&self) {
        for area in self.areas.take() {
            animate(&area, 0.0, IN_MS, |a| {
                if let Some(w) = a.root().and_downcast::<gtk::Window>() {
                    w.destroy();
                }
            });
        }
    }
}

fn animate(area: &gtk::DrawingArea, to: f64, ms: u32, done: impl Fn(&gtk::DrawingArea) + 'static) {
    let a = area.clone();
    let anim = adw::TimedAnimation::builder()
        .widget(area)
        .value_from(area.opacity())
        .value_to(to)
        .duration(ms)
        .easing(adw::Easing::EaseInOutCubic)
        .target(&adw::CallbackAnimationTarget::new(move |v| a.set_opacity(v)))
        .build();
    let a = area.clone();
    anim.connect_done(move |_| done(&a));
    anim.play();
}

fn window(app: &adw::Application, monitor: &gdk::Monitor, area: &gtk::DrawingArea) -> gtk::Window {
    let w = gtk::Window::builder().application(app).css_classes(["shell"]).child(area).build();
    w.init_layer_shell();
    w.set_namespace(Some(NAMESPACE));
    w.set_layer(Layer::Overlay);
    w.set_monitor(Some(monitor));
    w.set_keyboard_mode(KeyboardMode::None);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        w.set_anchor(edge, true);
    }
    w.set_exclusive_zone(-1);
    // Clicks go through: input during the fade cancels it, and should still work.
    w.connect_realize(|w| {
        if let Some(s) = w.surface() {
            s.set_input_region(Some(&gtk::cairo::Region::create()));
        }
    });
    w
}
