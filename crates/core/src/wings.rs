//! The wings: small glass panes around the island, each on its own layer surface.
//! Modules make the glass panes; the surface shows while its glass pane is visible.

use crate::layer::{self, Side};
use crate::module::Ctx;
use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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
        // Anchored to the bottom only: centered horizontally.
        Side::Bottom => &[Edge::Bottom],
    }
}

/// The wing's layer window. It slides in from its edge when its glass pane
/// shows, and out when it hides. `delay_ms`: slide in at creation too.
pub fn window(
    ctx: &Ctx,
    monitor: &gdk::Monitor,
    side: Side,
    glass: &gtk::Widget,
    delay_ms: Option<u32>,
) -> gtk::Window {
    let attached = ctx.shell.config.get().appearance.attached;
    let window = layer::window(&ctx.shell.app, monitor, edges(side), attached);
    if side == Side::Left {
        // Windows stay clear of the glass pane.
        window.auto_exclusive_zone_enable();
    }
    let wrapper = layer::with_ears(glass, side);
    window.set_child(Some(&wrapper));
    // Escape gives the keyboard (Ctrl+Alt+Tab) back to the windows.
    let keys = gtk::EventControllerKey::new();
    let shell = Rc::downgrade(&ctx.shell);
    keys.connect_key_pressed(move |_, key, _, _| match (key, shell.upgrade()) {
        (gdk::Key::Escape, Some(shell)) => {
            shell.release_focus();
            gtk::glib::Propagation::Stop
        }
        _ => gtk::glib::Propagation::Proceed,
    });
    window.add_controller(keys);
    // Attached or floating: the margins move, and CSS animates the corners.
    let mover = layer::margin_mover(&window, edges(side));
    let w = wrapper.downgrade();
    ctx.shell.config.subscribe(move |c| {
        mover(c.appearance.attached);
        if let Some(w) = w.upgrade() {
            layer::set_attached(&w, side, c.appearance.attached);
        }
    });
    let edge = side.slide_edge();
    let anim: Rc<RefCell<Option<gtk::TickCallbackId>>> = Rc::default();
    // Set while this code changes the glass pane's visibility itself.
    let ours = Rc::new(Cell::new(false));
    // Weak: a strong ref would show the window again after a rebuild destroyed it.
    let (w, shell) = (window.downgrade(), ctx.shell.clone());
    glass.connect_visible_notify(move |p| {
        let Some(w) = w.upgrade().filter(|_| !ours.get()) else { return };
        if let Some(id) = anim.take() {
            id.remove();
        }
        if p.get_visible() {
            w.set_visible(true);
            let attached = shell.config.get().appearance.attached;
            anim.replace(Some(layer::slide_in(&w, edge, attached, 0)));
            return;
        }
        // Keep the glass pane drawn while it slides out, then hide it for real.
        // shortcut: a module that shows it again during the slide is missed
        // until its next change; track the module's wish if that shows up.
        ours.set(true);
        p.set_visible(true);
        ours.set(false);
        let (p, ours) = (p.downgrade(), ours.clone());
        anim.replace(layer::slide_out(&w, edge, move |w| {
            w.set_visible(false);
            if let Some(p) = p.upgrade() {
                ours.set(true);
                p.set_visible(false);
                ours.set(false);
            }
        }));
    });
    // Before the window shows: a slide decided when it shows (the dock hiding) comes
    // later, so it takes over the intro.
    if let Some(delay) = delay_ms.filter(|_| glass.get_visible()) {
        layer::slide_in(&window, edge, attached, delay);
    }
    // get_visible, not is_visible: is_visible is false while the window is hidden.
    window.set_visible(glass.get_visible());
    window
}
