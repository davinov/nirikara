//! The fake screen: a wallpaper with the island and the wings on top,
//! and room for one floating window (the settings app).

use crate::fake;
use gtk::prelude::*;
use niri_gtk_shell::island::Island;
use niri_gtk_shell::layer::{self, Side};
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
            .width_request(660)
            .height_request(600)
            .build();
        let overlay = gtk::Overlay::builder().child(&wallpaper).build();

        let island = shell.embed_island();
        island.root.set_halign(gtk::Align::Center);
        island.root.set_valign(gtk::Align::Start);
        island.root.set_margin_top(6);
        overlay.add_overlay(&island.root);

        let pill = wings::workspaces_pill();
        wings::workspaces::build(shell, &pill, Some(fake::OUTPUT.into()));
        let left = layer::with_ears(&pill, Side::Left);
        // Hidden with no tray icons, like on a real output.
        let pill = wings::pill();
        wings::tray::build(shell, &pill);
        let right = layer::with_ears(&pill, Side::TopRight);
        let r = right.clone();
        shell.services.tray.items.subscribe(move |items| r.set_visible(!items.is_empty()));
        // Same places as on a real output: workspaces centered on the left edge,
        // tray in the top-right corner.
        for (pill, halign, valign) in
            [(&left, gtk::Align::Start, gtk::Align::Center), (&right, gtk::Align::End, gtk::Align::Start)]
        {
            pill.set_halign(halign);
            pill.set_valign(valign);
            pill.set_margin_top(6);
            pill.set_margin_start(8);
            pill.set_margin_end(8);
            overlay.add_overlay(pill);
        }
        // Like the real shell: attached pills lose their margin and corners on that edge.
        let (i, l, r) = (island.root.clone(), left.clone(), right.clone());
        let island_ref = island.clone();
        shell.config.subscribe(move |c| {
            let on = c.appearance.attached;
            let gap = if on { 0 } else { 6 };
            i.set_margin_top(gap);
            r.set_margin_top(gap);
            l.set_margin_start(if on { 0 } else { 8 });
            r.set_margin_end(if on { 0 } else { 8 });
            island_ref.set_attached(on);
            layer::set_attached(&r, Side::TopRight, on);
            layer::set_attached(&l, Side::Left, on);
        });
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
