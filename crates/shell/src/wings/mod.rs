//! The wings: small pills in the top corners.
//! Left: workspaces. Right: tray and status icons.

mod status;
mod tray;
mod workspaces;

use crate::island::Island;
use crate::layer;
use crate::shell::Shell;
use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::Edge;
use std::rc::Rc;

fn pill() -> gtk::Box {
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

pub fn right(shell: &Rc<Shell>, monitor: &gdk::Monitor, island: &Rc<Island>) -> gtk::Window {
    let window = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Right]);
    let root = pill();
    let tray = tray::build(shell);
    root.append(&tray);
    root.append(&status::build(shell, Rc::downgrade(island)));
    let t = tray.clone();
    let items = shell.services.tray.items.clone();
    shell.config.subscribe(move |c| t.set_visible(c.wings.tray && !items.get().is_empty()));
    window.set_child(Some(&root));
    window.present();
    window
}
