//! The wings: small pills in the top corners.
//! Left: workspaces. Right: system tray.

pub mod tray;
pub mod workspaces;

use crate::layer;
use crate::shell::Shell;
use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::Edge;
use std::rc::Rc;

pub fn pill() -> gtk::Box {
    gtk::Box::builder().spacing(2).css_classes(["pill", "wing"]).build()
}

pub fn left(shell: &Rc<Shell>, monitor: &gdk::Monitor, connector: Option<String>) -> gtk::Window {
    let window = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Left]);
    let root = pill();
    let has_workspaces = workspaces::build(shell, &root, connector);
    window.set_child(Some(&root));
    // Hidden when disabled in the config or when niri gives no workspaces.
    let w = window.clone();
    let sync = move |enabled: bool| w.set_visible(enabled && has_workspaces.get());
    let config = shell.config.clone();
    let s = sync.clone();
    shell.config.subscribe(move |c| s(c.wings.workspaces));
    shell.services.niri.state.subscribe(move |_| sync(config.get().wings.workspaces));
    window
}

pub fn right(shell: &Rc<Shell>, monitor: &gdk::Monitor) -> gtk::Window {
    let window = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Right]);
    let root = pill();
    tray::build(shell, &root);
    window.set_child(Some(&root));
    // Hidden when disabled in the config or when no app has a tray icon.
    let w = window.clone();
    let items = shell.services.tray.items.clone();
    let sync = move |enabled: bool| w.set_visible(enabled && !items.get().is_empty());
    let config = shell.config.clone();
    let s = sync.clone();
    shell.config.subscribe(move |c| s(c.wings.tray));
    shell.services.tray.items.subscribe(move |_| sync(config.get().wings.tray));
    window
}
