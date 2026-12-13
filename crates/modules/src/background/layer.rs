//! The wallpaper: an image and a color from the `[background]` config,
//! drawn on niri's background layer.

use super::generative::{self, HEIGHT, Params, WIDTH};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use niri_shell_config::{Config, Fit, Mode};
use niri_shell_core::Observable;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The generative background redraws this often. It moves slowly, so 5 frames a
/// second look smooth and cost little.
const FRAME: Duration = Duration::from_millis(200);
/// Speed 1.0 in the config: one blob crosses the screen in a few minutes.
const TIME_SCALE: f64 = 0.35;

const NAMESPACE: &str = "niri-gtk-shell-background";
/// Matched by the niri `layer-rule` that puts it behind the workspaces in the overview.
const BACKDROP_NAMESPACE: &str = "niri-gtk-shell-backdrop";

#[derive(Clone, PartialEq)]
pub struct Look {
    /// `None`: the color only.
    pub texture: Option<gdk::Texture>,
    pub fit: gtk::ContentFit,
}

pub struct Background {
    pub look: Rc<Observable<Look>>,
    /// The color, as a display-wide rule for `.niri-background`.
    css: gtk::CssProvider,
    /// The last image asked for, and its texture (`None` if it failed to load).
    loaded: RefCell<Option<(String, Option<gdk::Texture>)>>,
    /// Generative mode: what to draw, and the speed. `None` in image mode.
    generative: RefCell<Option<(Arc<Params>, f64)>>,
    timer: RefCell<Option<glib::SourceId>>,
    /// A frame is being drawn on a worker thread.
    drawing: Cell<bool>,
    /// A draw was asked for meanwhile, so the latest settings show even when still.
    again: Cell<bool>,
}

impl Background {
    pub fn new(config: &Rc<Observable<Config>>) -> Rc<Self> {
        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let this = Rc::new(Self {
            look: Observable::new(Look { texture: None, fit: gtk::ContentFit::Cover }),
            css,
            loaded: RefCell::new(None),
            generative: RefCell::new(None),
            timer: RefCell::new(None),
            drawing: Cell::new(false),
            again: Cell::new(false),
        });
        let (weak, c) = (Rc::downgrade(&this), config.clone());
        config.subscribe(move |_| {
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
        self.css.load_from_string(&format!(".niri-background {{ background-color: {color}; }}"));

        let fit = match bg.fit {
            Fit::Zoom => gtk::ContentFit::Cover,
            Fit::Fit => gtk::ContentFit::Contain,
            Fit::Stretch => gtk::ContentFit::Fill,
            Fit::Center => gtk::ContentFit::ScaleDown,
        };
        if bg.mode == Mode::Generative {
            let g = &bg.generative;
            self.generative.replace(Some((Arc::new(Params::new(&g.colors, g.swirl)), g.speed.clamp(0.0, 10.0))));
            self.animate(g.speed > 0.0);
            return;
        }
        self.generative.replace(None);
        self.animate(false);
        if bg.image.is_empty() {
            self.look.update(Look { texture: None, fit });
            return;
        }
        if let Some((done, texture)) = &*self.loaded.borrow()
            && *done == bg.image
        {
            self.look.update(Look { texture: texture.clone(), fit });
            return;
        }
        // Big images take a moment to decode: load them off the main thread.
        let (this, config) = (self.clone(), config.clone());
        glib::spawn_future_local(async move {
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

    /// Draws a frame now, and every `FRAME` while `moving`.
    fn animate(self: &Rc<Self>, moving: bool) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
        self.draw();
        if moving {
            let weak = Rc::downgrade(self);
            let id = glib::timeout_add_local(FRAME, move || match weak.upgrade() {
                Some(this) => {
                    this.draw();
                    glib::ControlFlow::Continue
                }
                None => glib::ControlFlow::Break,
            });
            self.timer.replace(Some(id));
        }
    }

    /// One generative frame, drawn off the main thread. Skipped while the last one is still drawing.
    fn draw(self: &Rc<Self>) {
        let Some((params, speed)) = self.generative.borrow().clone() else { return };
        if self.drawing.replace(true) {
            self.again.set(true);
            return;
        }
        // Wall-clock time: the lock screen and the desktop show the same frame.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        // shortcut: the pattern jumps once a day at the wrap; a seamless loop would need periodic motion.
        let t = (now.as_secs_f64() % 86_400.0) * speed * TIME_SCALE;
        let this = self.clone();
        glib::spawn_future_local(async move {
            let pixels = gio::spawn_blocking(move || generative::render(&params, t)).await;
            this.drawing.set(false);
            if this.again.replace(false) {
                this.draw();
            }
            // A late frame after a switch to image mode is dropped.
            let (Ok(pixels), true) = (pixels, this.generative.borrow().is_some()) else { return };
            let bytes: Vec<u8> = pixels.iter().flat_map(|v| v.to_ne_bytes()).collect();
            let texture = gdk::MemoryTexture::new(
                WIDTH as i32,
                HEIGHT as i32,
                gdk::MemoryFormat::R32g32b32Float,
                &glib::Bytes::from_owned(bytes),
                WIDTH * 12,
            );
            this.look.update(Look { texture: Some(texture.upcast()), fit: gtk::ContentFit::Cover });
        });
    }

    /// The wallpaper as a widget: the color, and the image on top. A new image
    /// fades in over the old one, so generative frames blend into smooth motion.
    pub fn widget(&self) -> gtk::Widget {
        let picture = || gtk::Picture::builder().hexpand(true).vexpand(true).build();
        let (back, front) = (picture(), picture());
        front.set_can_target(false);
        let root = gtk::Overlay::builder().child(&back).css_classes(["niri-background"]).build();
        root.add_overlay(&front);
        let f = front.clone();
        let fade = adw::TimedAnimation::builder()
            .widget(&root)
            .value_from(1.0)
            .value_to(0.0)
            // A frame lasts until the next one: the blend never stops while moving.
            .duration(FRAME.as_millis() as u32)
            .easing(adw::Easing::Linear)
            .target(&adw::CallbackAnimationTarget::new(move |v| f.set_opacity(v)))
            .build();
        let (b, f) = (back.downgrade(), front.downgrade());
        self.look.subscribe(move |look| {
            let (Some(back), Some(front)) = (b.upgrade(), f.upgrade()) else { return };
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
        let picture = self.widget();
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
}
