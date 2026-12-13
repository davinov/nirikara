//! The wings: small glass panes around the island, each on its own layer surface.
//! Modules make the glass panes; the surface shows while its glass pane is visible.

use crate::layer::{self, Side};
use crate::module::Ctx;
use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, LayerShell};

pub fn glass() -> gtk::Box {
    gtk::Box::builder().spacing(2).css_classes(["glass", "wing"]).build()
}

/// The screen edges a wing sits on.
fn edges(side: Side) -> &'static [Edge] {
    match side {
        Side::Top => &[Edge::Top],
        // Anchored to the left edge only: layer shell centers it vertically.
        Side::Left => &[Edge::Left],
        Side::TopRight => &[Edge::Top, Edge::Right],
    }
}

pub fn window(ctx: &Ctx, monitor: &gdk::Monitor, side: Side, glass: &gtk::Widget) -> gtk::Window {
    let attached = ctx.shell.config.get().appearance.attached;
    let window = layer::window(&ctx.shell.app, monitor, edges(side), attached);
    if side == Side::Left {
        // Windows stay clear of the glass pane.
        window.auto_exclusive_zone_enable();
    }
    let wrapper = layer::with_ears(glass, side);
    window.set_child(Some(&wrapper));
    // Attached or floating: the margins move, and CSS animates the corners.
    let mover = layer::margin_mover(&window, edges(side));
    let w = wrapper.downgrade();
    ctx.shell.config.subscribe(move |c| {
        mover(c.appearance.attached);
        if let Some(w) = w.upgrade() {
            layer::set_attached(&w, side, c.appearance.attached);
        }
    });
    // Weak: a strong ref would show the window again after a rebuild destroyed it.
    let w = window.downgrade();
    glass.connect_visible_notify(move |p| {
        if let Some(w) = w.upgrade() {
            w.set_visible(p.get_visible());
        }
    });
    // get_visible, not is_visible: is_visible is false while the window is hidden.
    window.set_visible(glass.get_visible());
    window
}
