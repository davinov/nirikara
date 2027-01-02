//! Layer-shell window setup shared by the island and the wings.

use gtk::prelude::*;
use gtk::{gdk, glib};
pub use gtk4_layer_shell::Edge;
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Namespace matched by the niri `layer-rule` that adds blur. Attached glass panes
/// keep it too, so the switch can animate (a new namespace means a new window).
pub const NAMESPACE: &str = "nirikara";
/// Not blurred: the click catcher must stay invisible.
pub const CATCHER_NAMESPACE: &str = "nirikara-catcher";
/// The catcher while a modal page shows: niri blurs what is behind it.
pub const MODAL_NAMESPACE: &str = "nirikara-modal";
/// Gap between the screen edge and the glass panes.
pub const MARGIN: i32 = 6;
/// Height of a collapsed glass pane. Keep in sync with `.glass` in style.css.
pub const GLASS_HEIGHT: i32 = 34;
/// Length of the attached/floating move. Keep in sync with the transitions in style.css.
const MOVE_US: f64 = 150_000.0;
/// Length of the login slide-in.
const INTRO_US: f64 = 650_000.0;
/// Length of a glass pane's slide out, and of a window's fade.
const OUT_US: f64 = 220_000.0;
/// An animation with no frames jumps to its end this long after it should be over.
const LATE: Duration = Duration::from_secs(1);

/// The gap to `edge`: none when attached.
fn margin(edge: Edge, attached: bool) -> i32 {
    match (attached, edge) {
        (true, _) => 0,
        (false, Edge::Top) => MARGIN,
        (false, _) => MARGIN + 2,
    }
}

/// A transparent top-layer window on `monitor`, anchored to `edges`.
/// With `attached`, it touches those edges: no margin there.
pub fn window(app: &adw::Application, monitor: &gdk::Monitor, edges: &[Edge], attached: bool) -> gtk::Window {
    let w = gtk::Window::builder().application(app).resizable(false).css_classes(["shell"]).build();
    w.init_layer_shell();
    w.set_namespace(Some(NAMESPACE));
    w.set_layer(Layer::Top);
    w.set_monitor(Some(monitor));
    w.set_keyboard_mode(KeyboardMode::None);
    for edge in edges {
        w.set_anchor(*edge, true);
        w.set_margin(*edge, margin(*edge, attached));
    }
    // Corner windows must not be pushed down by the island's exclusive zone.
    w.set_exclusive_zone(-1);
    w
}

/// The logical size of the screen named `connector`.
pub fn screen_size(connector: &str) -> Option<(i32, i32)> {
    let monitors = gdk::Display::default()?.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .find(|m| m.connector().as_deref() == Some(connector))
        .map(|m| (m.geometry().width(), m.geometry().height()))
}

/// Returns a function that moves `window` to its attached or floating
/// margins, one step per frame. A new call replaces a move in progress.
pub fn margin_mover(window: &gtk::Window, edges: &'static [Edge]) -> impl Fn(bool) + 'static {
    let window = window.downgrade();
    let target: Cell<Option<bool>> = Cell::new(None);
    let tick: RefCell<Option<gtk::TickCallbackId>> = RefCell::new(None);
    move |attached| {
        let Some(w) = window.upgrade() else { return };
        if target.replace(Some(attached)) == Some(attached) {
            return;
        }
        if let Some(t) = tick.take() {
            t.remove();
        }
        let from: Vec<i32> = edges.iter().map(|e| w.margin(*e)).collect();
        if !w.is_mapped() {
            // No frames while hidden: jump.
            edges.iter().for_each(|e| w.set_margin(*e, margin(*e, attached)));
            return;
        }
        let start = Cell::new(None);
        let id = w.add_tick_callback(move |w, clock| {
            let now = clock.frame_time();
            let first = start.get().unwrap_or(now);
            start.set(Some(first));
            let t = ((now - first) as f64 / MOVE_US).min(1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            for (edge, from) in edges.iter().zip(&from) {
                let to = margin(*edge, attached);
                w.set_margin(*edge, from + ((to - from) as f64 * ease).round() as i32);
            }
            if t < 1.0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
        tick.replace(Some(id));
    }
}

thread_local! {
    /// Each window's latest slide, by id.
    static SLIDES: RefCell<Vec<(glib::WeakRef<gtk::Window>, u64)>> = const { RefCell::new(Vec::new()) };
    static NEXT_SLIDE: Cell<u64> = const { Cell::new(0) };
}

/// A new slide of `window` takes over: the one running stops at its next frame,
/// without its `done`. So when two decide (the intro, the dock's hiding), the last wins.
fn claim(window: &gtk::Window) -> u64 {
    let id = NEXT_SLIDE.get() + 1;
    NEXT_SLIDE.set(id);
    SLIDES.with_borrow_mut(|slides| {
        slides.retain(|(w, _)| w.upgrade().is_some_and(|w| &w != window));
        slides.push((window.downgrade(), id));
    });
    id
}

/// Whether the slide `id` is still its window's latest.
fn latest(id: u64) -> bool {
    SLIDES.with_borrow(|slides| slides.iter().any(|(_, i)| *i == id))
}

/// Login intro: `window` starts past the screen's `edge`, then slides in to its
/// place after `delay_ms`, with a small overshoot. It starts when the window shows.
pub fn slide_in(window: &gtk::Window, edge: Edge, attached: bool, delay_ms: u32) -> gtk::TickCallbackId {
    slide_in_for(window, edge, attached, delay_ms, INTRO_US)
}

/// [`slide_in`] over `us` microseconds: the dock's reveal is quicker than the intro.
pub fn slide_in_for(window: &gtk::Window, edge: Edge, attached: bool, delay_ms: u32, us: f64) -> gtk::TickCallbackId {
    // Off screen until the first frame tells the window's real size.
    window.set_margin(edge, -1000);
    let (to, delay) = (margin(edge, attached), f64::from(delay_ms) * 1000.0);
    let (start, placed, id) = (Cell::new(None), Cell::new(false), claim(window));
    window.add_tick_callback(move |w, clock| {
        if !latest(id) {
            return glib::ControlFlow::Break;
        }
        let size = match edge {
            Edge::Left | Edge::Right => w.width(),
            _ => w.height(),
        };
        let from = -size;
        // niri slows the frames of a window fully off screen: the next one could come
        // after the slide's end. One pixel in, they come at once. The slide starts then.
        if !placed.replace(true) {
            w.set_margin(edge, from + 1);
            return glib::ControlFlow::Continue;
        }
        let now = clock.frame_time();
        let first = *start.get().get_or_insert(now);
        start.set(Some(first));
        let t = (((now - first) as f64 - delay) / us).clamp(0.0, 1.0);
        // Ease out with a slight overshoot ("back"), so the pane settles in place.
        // Attached, an overshoot would lift it off the edge: no overshoot then.
        let (c1, u) = (if attached { 0.0 } else { 1.2 }, t - 1.0);
        let ease = 1.0 + (c1 + 1.0) * u.powi(3) + c1 * u.powi(2);
        // At least one pixel in, so the frames keep coming (see above).
        w.set_margin(edge, (from + ((to - from) as f64 * ease).round() as i32).max(from + 1));
        if t < 1.0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    })
}

/// Runs `step(t)` on each frame for `us`, with `t` from 0 to 1, then `done`.
/// A hidden window gets no frames: it jumps to the end. `slide`: the id from
/// [`claim`]; a newer slide stops it.
fn animate(
    window: &gtk::Window,
    slide: Option<u64>,
    us: f64,
    step: impl Fn(&gtk::Window, f64) + 'static,
    done: impl FnOnce(&gtk::Window) + 'static,
) -> Option<gtk::TickCallbackId> {
    if !window.get_visible() {
        step(window, 1.0);
        done(window);
        return None;
    }
    let (start, end) = (Cell::new(None), Rc::new((step, RefCell::new(Some(done)))));
    // niri sends no frames to a window it does not show, like the backdrop outside
    // the overview. A timer then jumps to the end. It does nothing once the
    // callback below is gone: finished, or removed by the caller.
    let (w, late) = (window.downgrade(), Rc::downgrade(&end));
    glib::timeout_add_local_once(Duration::from_micros(us as u64) + LATE, move || {
        let (Some(w), Some(end)) = (w.upgrade(), late.upgrade()) else { return };
        if slide.is_none_or(latest)
            && let Some(f) = end.1.take()
        {
            (end.0)(&w, 1.0);
            f(&w);
        }
    });
    Some(window.add_tick_callback(move |w, clock| {
        // The timer ended it, or a newer slide took over.
        if end.1.borrow().is_none() || slide.is_some_and(|id| !latest(id)) {
            return glib::ControlFlow::Break;
        }
        let now = clock.frame_time();
        let first = *start.get().get_or_insert(now);
        start.set(Some(first));
        let t = ((now - first) as f64 / us).min(1.0);
        (end.0)(w, t);
        if t < 1.0 {
            return glib::ControlFlow::Continue;
        }
        if let Some(f) = end.1.take() {
            f(w);
        }
        glib::ControlFlow::Break
    }))
}

/// The reverse of [`slide_in`]: the glass pane leaves past the screen's `edge`, then `done`.
pub fn slide_out(
    window: &gtk::Window,
    edge: Edge,
    done: impl FnOnce(&gtk::Window) + 'static,
) -> Option<gtk::TickCallbackId> {
    let from = window.margin(edge);
    let step = move |w: &gtk::Window, t: f64| {
        let size = match edge {
            Edge::Left | Edge::Right => w.width(),
            _ => w.height(),
        };
        // Ease in: it speeds up as it leaves.
        let to = -size;
        w.set_margin(edge, from + ((to - from) as f64 * t.powi(3)).round() as i32);
    };
    animate(window, Some(claim(window)), OUT_US, step, done)
}

/// Fades a full-screen window in (`true`) or out, then `done`.
pub fn fade(window: &gtk::Window, show: bool, done: impl FnOnce(&gtk::Window) + 'static) {
    let step = move |w: &gtk::Window, t: f64| w.set_opacity(if show { t } else { 1.0 - t });
    animate(window, None, OUT_US, step, done);
}

/// Where an attached glass pane touches the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Top,
    Left,
    /// The top-left corner: touches the top and left edges.
    TopLeft,
    /// The top-right corner: touches the top and right edges.
    TopRight,
    /// The bottom edge, centered (the dock).
    Bottom,
}

impl Side {
    /// The edge a glass pane slides in from and out to.
    pub fn slide_edge(self) -> Edge {
        match self {
            Side::Top => Edge::Top,
            Side::Left | Side::TopLeft => Edge::Left,
            Side::TopRight => Edge::Right,
            Side::Bottom => Edge::Bottom,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Left => "left",
            Side::TopLeft => "top-left",
            Side::TopRight => "top-right",
            Side::Bottom => "bottom",
        }
    }
}

/// `glass` with two small "ears". When attached, they curve the glass pane into the
/// screen edges of `side` (concave corners); otherwise they take no space. A top
/// corner has one ear, into the top edge: one row tall, it reads as a piece of
/// the top bar, so it meets the side edge with a square corner.
pub fn with_ears(glass: &impl IsA<gtk::Widget>, side: Side) -> gtk::Widget {
    let grid = gtk::Grid::builder().css_classes(["ears", &format!("ears-{}", side.name())]).build();
    let start = ear(side, "ear-start");
    let end = ear(side, "ear-end");
    // (column, row) of the glass pane and the ear after it.
    let ((pc, pr), (ec, er)) = match side {
        Side::Top | Side::Bottom | Side::TopLeft | Side::TopRight => ((1, 0), (2, 0)),
        Side::Left => ((0, 1), (0, 2)),
    };
    match side {
        Side::Top | Side::TopLeft | Side::TopRight => [&start, &end].iter().for_each(|e| e.set_valign(gtk::Align::Start)),
        Side::Bottom => [&start, &end].iter().for_each(|e| e.set_valign(gtk::Align::End)),
        Side::Left => [&start, &end].iter().for_each(|e| e.set_halign(gtk::Align::Start)),
    }
    if side != Side::TopLeft {
        grid.attach(&start, 0, 0, 1, 1);
    }
    grid.attach(glass, pc, pr, 1, 1);
    if side != Side::TopRight {
        grid.attach(&end, ec, er, 1, 1);
    }
    grid.upcast()
}

/// An ear's size, in pixels: the radius of its curve.
const EAR: usize = 16;

/// Each ear's cut circle: its center, at a corner of the ear (0 or 16 on each axis).
const EAR_CIRCLES: [(Side, &str, (f64, f64)); 8] = [
    (Side::Top, "ear-start", (0.0, 16.0)),
    (Side::Top, "ear-end", (16.0, 16.0)),
    (Side::TopLeft, "ear-end", (16.0, 16.0)),
    (Side::TopRight, "ear-start", (0.0, 16.0)),
    (Side::Left, "ear-start", (16.0, 0.0)),
    (Side::Left, "ear-end", (16.0, 16.0)),
    (Side::Bottom, "ear-start", (0.0, 0.0)),
    (Side::Bottom, "ear-end", (16.0, 0.0)),
];

/// An ear: one row per pixel. A blur region is only a rounded rectangle, so each
/// row carries the blur over the filled part of the ear (sized in [`ears_css`]),
/// and together they follow the curve. The tint is drawn over the rows: drawn
/// under them, GTK's backdrop-filter would blur it in and draw it twice.
fn ear(side: Side, class: &str) -> gtk::Overlay {
    let rows = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    let tint = gtk::Box::builder().css_classes(["ear-tint"]).can_target(false).build();
    let ear = gtk::Overlay::builder().child(&rows).css_classes(["ear", class]).build();
    ear.add_overlay(&tint);
    let center_x = EAR_CIRCLES.iter().find(|(s, c, _)| *s == side && *c == class).map_or(0.0, |e| e.2.0);
    // The filled part is on the side away from the circle's center.
    let halign = if center_x == 0.0 { gtk::Align::End } else { gtk::Align::Start };
    for i in 0..EAR {
        rows.append(&gtk::Box::builder().css_classes(["ear-row", &format!("row{i}")]).halign(halign).build());
    }
    ear
}

/// The size of every ear row while attached: as wide as the filled part of that row.
pub(crate) fn ears_css() -> String {
    let r = EAR as f64;
    let mut css = String::new();
    for (side, class, (_, cy)) in EAR_CIRCLES {
        let n = side.name();
        for i in 0..EAR {
            let dy = cy - (i as f64 + 0.5);
            let width = (r - (r * r - dy * dy).max(0.0).sqrt()).round();
            css += &format!(".ears-{n}.attached-{n} > .{class} > box > .row{i} {{ min-height: 1px; min-width: {width}px; }}\n");
        }
    }
    css
}

/// Attaches the glass pane in `wrapper` (from [`with_ears`]): square corners and
/// ears on the edges of `side`.
pub fn set_attached(wrapper: &impl IsA<gtk::Widget>, side: Side, attached: bool) {
    let class = format!("attached-{}", side.name());
    if attached {
        wrapper.add_css_class(&class);
    } else {
        wrapper.remove_css_class(&class);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ear_rows_follow_the_curve() {
        let css = super::ears_css();
        // The top island's left ear: nearly full at the screen edge, empty at the glass.
        assert!(css.contains(".ears-top.attached-top > .ear-start > box > .row0 { min-height: 1px; min-width: 12px; }"));
        assert!(css.contains(".ears-top.attached-top > .ear-start > box > .row15 { min-height: 1px; min-width: 0px; }"));
        // The dock's: the same curve, upside down.
        assert!(css.contains(".ears-bottom.attached-bottom > .ear-start > box > .row15 { min-height: 1px; min-width: 12px; }"));
        assert!(css.contains(".ears-bottom.attached-bottom > .ear-start > box > .row0 { min-height: 1px; min-width: 0px; }"));
    }
}
