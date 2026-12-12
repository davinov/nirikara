//! Layer-shell window setup shared by the island and the wings.

use gtk::gdk;
use gtk::prelude::*;
pub use gtk4_layer_shell::Edge;
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};

/// Namespace matched by the niri `layer-rule` that adds blur.
/// Attached pills add `-top`, `-left` or `-top-right`: their rules square the
/// corners on those edges.
pub const NAMESPACE: &str = "niri-gtk-shell";
/// Not blurred: the click catcher must stay invisible.
pub const CATCHER_NAMESPACE: &str = "niri-gtk-shell-catcher";
/// Gap between the screen edge and the pills.
pub const MARGIN: i32 = 6;
/// Height of a collapsed pill. Keep in sync with `.pill` in style.css.
pub const PILL_HEIGHT: i32 = 34;

/// A transparent top-layer window on `monitor`, anchored to `edges`.
/// With `attached`, it touches those edges: no margin there.
pub fn window(app: &adw::Application, monitor: &gdk::Monitor, edges: &[Edge], attached: bool) -> gtk::Window {
    let w = gtk::Window::builder().application(app).resizable(false).css_classes(["shell"]).build();
    w.init_layer_shell();
    let side = match edges {
        [Edge::Top] => Some(Side::Top),
        [Edge::Left] => Some(Side::Left),
        [Edge::Top, Edge::Right] => Some(Side::TopRight),
        _ => None,
    };
    let namespace = match side.filter(|_| attached) {
        Some(side) => format!("{NAMESPACE}-{}", side.name()),
        None => NAMESPACE.to_string(),
    };
    w.set_namespace(Some(&namespace));
    w.set_layer(Layer::Top);
    w.set_monitor(Some(monitor));
    w.set_keyboard_mode(KeyboardMode::None);
    for edge in edges {
        w.set_anchor(*edge, true);
        w.set_margin(*edge, if *edge == Edge::Top { MARGIN } else { MARGIN + 2 });
    }
    if attached {
        edges.iter().for_each(|e| w.set_margin(*e, 0));
    }
    // Corner windows must not be pushed down by the island's exclusive zone.
    w.set_exclusive_zone(-1);
    w
}

/// Where an attached pill touches the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Top,
    Left,
    /// The top-right corner: touches the top and right edges.
    TopRight,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Left => "left",
            Side::TopRight => "top-right",
        }
    }
}

/// `pill` with two small "ears". When attached, they curve the pill into the
/// screen edges of `side` (concave corners); otherwise they take no space.
pub fn with_ears(pill: &impl IsA<gtk::Widget>, side: Side) -> gtk::Widget {
    let grid = gtk::Grid::builder().css_classes(["ears"]).build();
    let start = gtk::Box::builder().css_classes(["ear", "ear-start"]).build();
    let end = gtk::Box::builder().css_classes(["ear", "ear-end"]).build();
    // (column, row) of the pill and the ear after it.
    let ((pc, pr), (ec, er)) = match side {
        Side::Top => ((1, 0), (2, 0)),
        Side::Left => ((0, 1), (0, 2)),
        Side::TopRight => ((1, 0), (1, 1)),
    };
    match side {
        Side::Top => [&start, &end].iter().for_each(|e| e.set_valign(gtk::Align::Start)),
        Side::Left => [&start, &end].iter().for_each(|e| e.set_halign(gtk::Align::Start)),
        Side::TopRight => {
            start.set_valign(gtk::Align::Start);
            end.set_halign(gtk::Align::End);
        }
    }
    grid.attach(&start, 0, 0, 1, 1);
    grid.attach(pill, pc, pr, 1, 1);
    grid.attach(&end, ec, er, 1, 1);
    grid.upcast()
}

/// Attaches the pill in `wrapper` (from [`with_ears`]): square corners and
/// ears on the edges of `side`.
pub fn set_attached(wrapper: &impl IsA<gtk::Widget>, side: Side, attached: bool) {
    let class = format!("attached-{}", side.name());
    if attached {
        wrapper.add_css_class(&class);
    } else {
        wrapper.remove_css_class(&class);
    }
}
