//! The wings: small pills around the island.
//! Left edge: workspaces, stacked vertically like niri's. Top right: system tray.

pub mod tray;
pub mod workspaces;

use crate::layer::{self, Side};
use crate::shell::Shell;
use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, LayerShell};
use std::rc::Rc;

pub fn pill() -> gtk::Box {
    gtk::Box::builder().spacing(2).css_classes(["pill", "wing"]).build()
}

/// The vertical pill for the workspaces.
pub fn workspaces_pill() -> gtk::Box {
    let root = pill();
    root.set_orientation(gtk::Orientation::Vertical);
    root.add_css_class("workspaces");
    root
}

pub fn left(shell: &Rc<Shell>, monitor: &gdk::Monitor, connector: Option<String>) -> gtk::Window {
    // Anchored to the left edge only: layer shell centers it vertically.
    let attached = shell.config.get().appearance.attached;
    let window = layer::window(&shell.app, monitor, &[Edge::Left], attached);
    // Windows stay clear of the pill.
    window.auto_exclusive_zone_enable();
    let root = workspaces_pill();
    let has_workspaces = workspaces::build(shell, &root, connector);
    let wrapper = layer::with_ears(&root, Side::Left);
    layer::set_attached(&wrapper, Side::Left, attached);
    window.set_child(Some(&wrapper));
    // Hidden when disabled in the config or when niri gives no workspaces.
    // Weak: a strong ref would show the window again after a rebuild destroyed it.
    let w = window.downgrade();
    let sync = move |enabled: bool| {
        if let Some(w) = w.upgrade() {
            w.set_visible(enabled && has_workspaces.get());
        }
    };
    let config = shell.config.clone();
    let s = sync.clone();
    shell.config.subscribe(move |c| s(c.wings.workspaces));
    shell.services.niri.state.subscribe(move |_| sync(config.get().wings.workspaces));
    window
}

pub fn right(shell: &Rc<Shell>, monitor: &gdk::Monitor) -> gtk::Window {
    let attached = shell.config.get().appearance.attached;
    let window = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Right], attached);
    let root = pill();
    tray::build(shell, &root);
    // In the top-right corner: attached, it touches both edges.
    let wrapper = layer::with_ears(&root, Side::TopRight);
    layer::set_attached(&wrapper, Side::TopRight, attached);
    window.set_child(Some(&wrapper));
    // Hidden when disabled in the config or when no app has a tray icon.
    let w = window.downgrade();
    let items = shell.services.tray.items.clone();
    let sync = move |enabled: bool| {
        if let Some(w) = w.upgrade() {
            w.set_visible(enabled && !items.get().is_empty());
        }
    };
    let config = shell.config.clone();
    let s = sync.clone();
    shell.config.subscribe(move |c| s(c.wings.tray));
    shell.services.tray.items.subscribe(move |_| sync(config.get().wings.tray));
    window
}
