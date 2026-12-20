//! The wallpaper: an image and a color from the `[background]` config,
//! drawn on niri's background layer.

use super::generative::{self, Params};
use super::shader;
use gtk::prelude::*;
use gtk::{gdk, gio};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use nirikara_config::{Config, Fit, Mode, Pattern};
use nirikara_core::Observable;
use std::cell::RefCell;
use std::rc::Rc;

/// A new image fades in over the old one this fast, in ms.
const FADE: u32 = 200;

const NAMESPACE: &str = "nirikara-background";
/// Matched by the niri `layer-rule` that puts it behind the workspaces in the overview.
const BACKDROP_NAMESPACE: &str = "nirikara-backdrop";

#[derive(Clone, PartialEq)]
pub struct Look {
    /// `None`: the color only.
    pub texture: Option<gdk::Texture>,
    pub fit: gtk::ContentFit,
    /// Generative mode: the GPU draws this instead of the image.
    pub generative: Option<Params>,
}

/// When the generative background stops moving (it keeps its last frame).
#[derive(Default)]
pub struct Pause {
    /// power-profiles-daemon is in power-saver mode.
    pub power_saver: bool,
    /// niri's overview is open: every background shows.
    pub overview: bool,
    /// Screens whose focused window covers the whole screen.
    pub covered: std::collections::HashSet<String>,
}

impl Pause {
    /// Whether the background of `connector` (or its overview copy) may move.
    fn moving(&self, connector: Option<&str>, backdrop: bool) -> bool {
        if self.power_saver {
            return false;
        }
        // The overview copy shows only in the overview.
        self.overview || (!backdrop && !connector.is_some_and(|c| self.covered.contains(c)))
    }
}

/// GTK offloads only what lands on whole device pixels. At scale 1.75, the screen's
/// logical size (1646×1029 for 2880×1800) does not: this anchors `window` to the
/// top-left corner only, and rounds its size up. The extra pixels fall off the screen.
fn whole_pixels(window: &gtk::Window, monitor: &gdk::Monitor) {
    let fit = |w: &gtk::Window, m: &gdk::Monitor| {
        let (size, scale) = (m.geometry(), m.scale());
        let (width, height) = (whole(size.width(), scale), whole(size.height(), scale));
        w.set_default_size(width, height);
        w.set_size_request(width, height);
    };
    window.set_anchor(Edge::Right, false);
    window.set_anchor(Edge::Bottom, false);
    fit(window, monitor);
    let w = window.downgrade();
    monitor.connect_notify_local(None, move |m, p| {
        if matches!(p.name(), "scale" | "geometry")
            && let Some(w) = w.upgrade()
        {
            fit(&w, m);
        }
    });
}

/// The smallest logical length ≥ `length` that is a whole number of device pixels.
/// Wayland's fractional scales are n/120, so the step is 120 / gcd(n, 120).
fn whole(length: i32, scale: f64) -> i32 {
    let n = (scale * 120.0).round() as i32;
    let (mut a, mut b) = (n.max(1), 120);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let step = 120 / a;
    (length + step - 1) / step * step
}

pub struct Background {
    pub look: Rc<Observable<Look>>,
    pub pause: Rc<RefCell<Pause>>,
    /// The color, as a display-wide rule for `.niri-background`.
    css: gtk::CssProvider,
    /// The last image asked for, and its texture (`None` if it failed to load).
    loaded: RefCell<Option<(String, Option<gdk::Texture>)>>,
    /// The system's dark style. Not libadwaita's: "Always Dark" forces it in the shell.
    dark: Rc<Observable<bool>>,
}

impl Background {
    /// `dark`: the system's dark style, as `Appearance` reads it.
    pub fn new(config: &Rc<Observable<Config>>, dark: &Rc<Observable<bool>>) -> Rc<Self> {
        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let this = Rc::new(Self {
            look: Observable::new(Look { texture: None, fit: gtk::ContentFit::Cover, generative: None }),
            css,
            loaded: RefCell::new(None),
            pause: Rc::default(),
            dark: dark.clone(),
        });
        let (weak, c) = (Rc::downgrade(&this), config.clone());
        config.subscribe(move |_| {
            if let Some(this) = weak.upgrade() {
                this.reload(&c);
            }
        });
        // The generative colors follow dark style.
        let (weak, c) = (Rc::downgrade(&this), config.clone());
        dark.subscribe(move |_| {
            if let Some(this) = weak.upgrade() {
                this.reload(&c);
            }
        });
        this
    }

    fn reload(self: &Rc<Self>, config: &Rc<Observable<Config>>) {
        let bg = config.get().background;
        // Parsed, not pasted: the value goes into CSS.
        let color = gdk::RGBA::parse(bg.color.as_str()).unwrap_or(gdk::RGBA::BLACK);
        // The overview copy is scaled up a little, so the blur does not darken the screen edges.
        let blur = if bg.overview_blur {
            ".niri-background.backdrop > * { filter: blur(40px); transform: scale(1.1); }"
        } else {
            ""
        };
        self.css.load_from_string(&format!(".niri-background {{ background-color: {color}; }} {blur}"));

        let fit = match bg.fit {
            Fit::Zoom => gtk::ContentFit::Cover,
            Fit::Fit => gtk::ContentFit::Contain,
            Fit::Stretch => gtk::ContentFit::Fill,
            Fit::Center => gtk::ContentFit::ScaleDown,
        };
        if bg.mode == Mode::Generative {
            let g = &bg.generative;
            let colors = if self.dark.get() { &g.colors_dark } else { &g.colors };
            let hexagons = if g.pattern == Pattern::Glass { g.hexagons } else { 0 };
            let mut params = Params::new(colors, g.swirl, g.speed, hexagons, g.size);
            if g.pattern == Pattern::Stripes {
                params.stripes = if g.horizontal { 2 } else { 1 };
            }
            if g.pattern == Pattern::Custom {
                params.shader = generative::read_shader(&g.shader)
                    .inspect_err(|e| eprintln!("background: cannot read the shader {}: {e}", g.shader))
                    .ok();
            }
            let generative = Some(params);
            self.look.update(Look { texture: None, fit, generative });
            return;
        }
        if bg.image.is_empty() {
            self.look.update(Look { texture: None, fit, generative: None });
            return;
        }
        if let Some((done, texture)) = &*self.loaded.borrow()
            && *done == bg.image
        {
            self.look.update(Look { texture: texture.clone(), fit, generative: None });
            return;
        }
        // Big images take a moment to decode: load them off the main thread.
        let (this, config) = (self.clone(), config.clone());
        nirikara_core::spawn(async move {
            let file = gio::File::for_path(&bg.image);
            let texture = match gio::spawn_blocking(move || gdk::Texture::from_file(&file)).await {
                Ok(Ok(t)) => Some(t),
                Ok(Err(e)) => {
                    eprintln!("background: cannot load {}: {e}", bg.image);
                    None
                }
                Err(_) => None,
            };
            this.loaded.replace(Some((bg.image, texture)));
            // Shows it, unless the config moved on in the meantime: then this loads the new image.
            this.reload(&config);
        });
    }

    /// The wallpaper as a widget: the color, the image on top, or the GPU-drawn
    /// generative background. A new image fades in over the old one.
    pub fn widget(&self) -> gtk::Widget {
        self.widget_for(None, false)
    }

    /// [`Self::widget`] for one screen's background, or its overview copy.
    fn widget_for(&self, connector: Option<String>, backdrop: bool) -> gtk::Widget {
        let picture = || gtk::Picture::builder().hexpand(true).vexpand(true).build();
        let (back, front) = (picture(), picture());
        front.set_can_target(false);
        let root = gtk::Overlay::builder().child(&back).css_classes(["niri-background"]).build();
        root.add_overlay(&front);
        let params = Rc::new(RefCell::new(None));
        let pause = self.pause.clone();
        // A screen's background goes to niri as is. The overview copy is blurred by
        // GTK, and the gallery's is a small widget: GTK draws those itself.
        let offload = !backdrop && connector.is_some();
        let moving = move || pause.borrow().moving(connector.as_deref(), backdrop);
        let area: gtk::Widget = if offload {
            super::offload::widget(params.clone(), moving)
        } else {
            shader::area(params.clone(), moving).upcast()
        };
        root.add_overlay(&area);
        let f = front.clone();
        let fade = adw::TimedAnimation::builder()
            .widget(&root)
            .value_from(1.0)
            .value_to(0.0)
            .duration(FADE)
            .easing(adw::Easing::Linear)
            .target(&adw::CallbackAnimationTarget::new(move |v| f.set_opacity(v)))
            .build();
        let (b, f, a) = (back.downgrade(), front.downgrade(), area.downgrade());
        self.look.subscribe(move |look| {
            let (Some(back), Some(front), Some(area)) = (b.upgrade(), f.upgrade(), a.upgrade()) else { return };
            area.set_visible(look.generative.is_some());
            params.replace(look.generative.clone());
            // The GLArea, or the one the offload fell back to.
            let gl = area.downcast_ref::<gtk::GraphicsOffload>().and_then(|o| o.child()).unwrap_or_else(|| area.clone());
            if let Some(a) = gl.downcast_ref::<gtk::GLArea>() {
                a.queue_render();
            }
            // The old image goes on top, then fades out.
            front.set_paintable(back.paintable().as_ref());
            front.set_content_fit(back.content_fit());
            back.set_paintable(look.texture.as_ref());
            back.set_content_fit(look.fit);
            adw::prelude::AnimationExt::play(&fade);
        });
        root.upcast()
    }

    /// A full-screen window on niri's background layer. niri draws it inside each
    /// workspace; with `backdrop`, the niri rule moves it behind them, for the overview.
    pub fn window(&self, app: &adw::Application, monitor: &gdk::Monitor, backdrop: bool) -> gtk::Window {
        // Resizable, so it takes the full output size niri gives it.
        let picture = self.widget_for(monitor.connector().map(String::from), backdrop);
        if backdrop {
            // Blurred, like GNOME's overview. niri cannot blur it: nothing is behind it.
            picture.add_css_class("backdrop");
        }
        let w = gtk::Window::builder().application(app).resizable(true).child(&picture).build();
        w.init_layer_shell();
        w.set_namespace(Some(if backdrop { BACKDROP_NAMESPACE } else { NAMESPACE }));
        w.set_layer(Layer::Background);
        w.set_monitor(Some(monitor));
        w.set_keyboard_mode(KeyboardMode::None);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            w.set_anchor(edge, true);
        }
        w.set_exclusive_zone(-1);
        if !backdrop {
            whole_pixels(&w, monitor);
        }
        w
    }
}

#[cfg(test)]
mod tests {
    use gtk::gdk;

    #[test]
    fn colors_are_parsed_not_pasted() {
        assert!(gdk::RGBA::parse("red; } * { color: red").is_err());
        assert_eq!(gdk::RGBA::parse("#ff7800").unwrap().to_string(), "rgb(255,120,0)");
    }

    #[test]
    fn rounds_up_to_whole_device_pixels() {
        use super::whole;
        assert_eq!(whole(1646, 1.75), 1648);
        assert_eq!(whole(1029, 1.75), 1032);
        assert_eq!(whole(1800, 1.5), 1800);
        assert_eq!(whole(1645, 1.5), 1646);
        assert_eq!(whole(1440, 2.0), 1440);
        assert_eq!(whole(1029, 1.0), 1029);
    }

    #[test]
    fn pauses_when_saving_power_or_covered() {
        let mut p = super::Pause::default();
        assert!(p.moving(Some("DP-1"), false));
        assert!(!p.moving(Some("DP-1"), true), "the overview copy waits for the overview");
        p.covered.insert("DP-1".into());
        assert!(!p.moving(Some("DP-1"), false));
        assert!(p.moving(Some("HDMI-1"), false));
        assert!(p.moving(None, false), "the gallery and lock screen have no screen");
        p.overview = true;
        assert!(p.moving(Some("DP-1"), false) && p.moving(Some("DP-1"), true));
        p.power_saver = true;
        assert!(!p.moving(Some("DP-1"), false) && !p.moving(None, false));
    }
}
