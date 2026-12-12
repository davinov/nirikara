//! The fake screen: a wallpaper with the island and the wings on top,
//! and room for one floating window (the settings app).

use crate::fake;
use gtk::prelude::*;
use niri_gtk_shell::island::Island;
use niri_gtk_shell::shell::Shell;
use niri_gtk_shell::wings;
use std::cell::RefCell;
use std::rc::Rc;

pub struct Stage {
    pub shell: Rc<Shell>,
    pub island: Rc<Island>,
    pub overlay: gtk::Overlay,
    window: RefCell<Option<gtk::Widget>>,
}

impl Stage {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        // Big enough for the widest panel (calendar) and the tallest (quick settings).
        let wallpaper = gtk::Box::builder()
            .css_classes(["gallery-wallpaper"])
            .hexpand(true)
            .vexpand(true)
            .width_request(700)
            .height_request(600)
            .build();
        let overlay = gtk::Overlay::builder().child(&wallpaper).build();

        let island = shell.embed_island();
        island.root.set_halign(gtk::Align::Center);
        island.root.set_valign(gtk::Align::Start);
        island.root.set_margin_top(6);
        overlay.add_overlay(&island.root);

        let left = wings::workspaces_pill();
        wings::workspaces::build(shell, &left, Some(fake::OUTPUT.into()));
        // The fake tray has no items (they need a real app), so this pill stays hidden.
        let right = wings::pill();
        wings::tray::build(shell, &right);
        let r = right.clone();
        shell.services.tray.items.subscribe(move |items| r.set_visible(!items.is_empty()));
        // Same places as on a real output: workspaces centered on the left edge,
        // tray in the top-right corner.
        for (pill, halign, valign) in
            [(left, gtk::Align::Start, gtk::Align::Center), (right, gtk::Align::End, gtk::Align::Start)]
        {
            pill.set_halign(halign);
            pill.set_valign(valign);
            pill.set_margin_top(6);
            pill.set_margin_start(8);
            pill.set_margin_end(8);
            overlay.add_overlay(&pill);
        }
        Rc::new(Stage { shell: shell.clone(), island, overlay, window: RefCell::new(None) })
    }

    /// Back to the plain screen: island closed, no window.
    pub fn reset(&self) {
        self.island.collapse();
        if let Some(w) = self.window.take() {
            self.overlay.remove_overlay(&w);
        }
    }

    /// Shows `content` as a window in the middle of the screen, under the island.
    pub fn show_window(&self, content: &impl IsA<gtk::Widget>) {
        let w = content.as_ref();
        w.add_css_class("background");
        w.add_css_class("gallery-window");
        w.set_overflow(gtk::Overflow::Hidden);
        w.set_halign(gtk::Align::Center);
        w.set_valign(gtk::Align::Center);
        w.set_size_request(520, 540);
        w.set_margin_top(50);
        w.set_margin_bottom(20);
        self.overlay.add_overlay(w);
        self.window.replace(Some(w.clone()));
    }
}
