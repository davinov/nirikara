//! Layer-shell window setup shared by the island and the wings.

use gtk::gdk;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Namespace matched by the niri `layer-rule` that adds blur.
pub const NAMESPACE: &str = "niri-gtk-shell";
/// Not blurred: the click catcher must stay invisible.
pub const CATCHER_NAMESPACE: &str = "niri-gtk-shell-catcher";
/// Gap between the screen edge and the pills.
pub const MARGIN: i32 = 6;
/// Height of a collapsed pill. Keep in sync with `.pill` in style.css.
pub const PILL_HEIGHT: i32 = 34;

/// A transparent top-layer window on `monitor`, anchored to `edges`.
pub fn window(app: &adw::Application, monitor: &gdk::Monitor, edges: &[Edge]) -> gtk::Window {
    let w = gtk::Window::builder().application(app).resizable(false).css_classes(["shell"]).build();
    w.init_layer_shell();
    w.set_namespace(Some(NAMESPACE));
    w.set_layer(Layer::Top);
    w.set_monitor(Some(monitor));
    w.set_keyboard_mode(KeyboardMode::None);
    for edge in edges {
        w.set_anchor(*edge, true);
        w.set_margin(*edge, if *edge == Edge::Top { MARGIN } else { MARGIN + 2 });
    }
    // Corner windows must not be pushed down by the island's exclusive zone.
    w.set_exclusive_zone(-1);
    w
}
