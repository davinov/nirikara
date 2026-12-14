//! The fake screen: a wallpaper with the island and the wings on top,
//! and room for one floating window (the settings app).

use gtk::prelude::*;
use nirikara_core::island::Island;
use nirikara_core::layer::{self, Side};
use nirikara_core::{Ctx, Scope, Shell, wings};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Stage {
    pub shell: Rc<Shell>,
    pub island: Rc<Island>,
    pub overlay: gtk::Overlay,
    window: RefCell<Option<gtk::Widget>>,
    /// The corner wings' items keep their subscriptions while it lives.
    _corners: Vec<Rc<Scope>>,
}

/// Same places as on a real output.
fn align(side: Side) -> (gtk::Align, gtk::Align) {
    match side {
        Side::Top => (gtk::Align::Center, gtk::Align::Start),
        Side::Left => (gtk::Align::Start, gtk::Align::Center),
        Side::TopLeft => (gtk::Align::Start, gtk::Align::Start),
        Side::TopRight => (gtk::Align::End, gtk::Align::Start),
        Side::Bottom => (gtk::Align::Center, gtk::Align::End),
    }
}

/// Like the real shell: an attached glass pane loses its margin on the edges it touches.
fn set_margins(pane: &gtk::Widget, side: Side, attached: bool) {
    let (top, left, right) = if attached { (0, 0, 0) } else { (6, 8, 8) };
    match side {
        Side::Top => pane.set_margin_top(top),
        Side::Left => pane.set_margin_start(left),
        Side::Bottom => pane.set_margin_bottom(left),
        Side::TopLeft => {
            pane.set_margin_top(top);
            pane.set_margin_start(left);
        }
        Side::TopRight => {
            pane.set_margin_top(top);
            pane.set_margin_end(right);
        }
    }
}

impl Stage {
    pub fn new(shell: &Rc<Shell>) -> Rc<Self> {
        let reg = shell.registry();
        // The background module's wallpaper, or a plain color.
        let wallpaper = match &reg.gallery.stage_background {
            Some(make) => make(),
            None => gtk::Box::builder().css_classes(["view"]).build().upcast(),
        };
        // Big enough for the widest panel (calendar) and the tallest (quick settings).
        wallpaper.set_size_request(660, 600);
        let overlay = gtk::Overlay::builder().child(&wallpaper).build();

        let island = shell.embed_island();
        let mut panes = vec![(island.root.clone(), Side::Top)];
        let isl = island.clone();
        let ctx = Ctx { shell: shell.clone(), island: Rc::downgrade(&island), connector: None };
        let mut corners = Vec::new();
        let shared = wings::CORNERS.map(|side| {
            let glass = wings::glass();
            corners.push(wings::fill(&ctx, side, &glass));
            (side, glass.upcast::<gtk::Widget>())
        });
        let own = reg.wings.iter().map(|(side, make)| (*side, make(&ctx)));
        for (side, glass) in own.chain(shared) {
            let wrapper = layer::with_ears(&glass, side);
            // Like the layer window: shown while the glass pane is.
            glass.bind_property("visible", &wrapper, "visible").sync_create().build();
            panes.push((wrapper, side));
        }
        for (pane, side) in &panes {
            // Like the shell's windows: "Always Dark" gives it the dark colors.
            pane.add_css_class("shell-pane");
            let (h, v) = align(*side);
            pane.set_halign(h);
            pane.set_valign(v);
            overlay.add_overlay(pane);
        }
        shell.config.subscribe(move |c| {
            for (pane, side) in &panes {
                set_margins(pane, *side, c.appearance.attached);
                layer::set_attached(pane, *side, c.appearance.attached);
            }
            isl.set_attached(c.appearance.attached);
        });
        Rc::new(Stage { shell: shell.clone(), island, overlay, window: RefCell::new(None), _corners: corners })
    }

    /// Back to the plain screen: island closed, no window.
    pub fn reset(&self) {
        self.island.collapse();
        if let Some(w) = self.window.take() {
            self.overlay.remove_overlay(&w);
        }
    }

    /// Shows `content` over the whole screen, glass panes included, like the lock screen.
    pub fn show_cover(&self, content: &impl IsA<gtk::Widget>) {
        self.overlay.add_overlay(content);
        self.window.replace(Some(content.as_ref().clone()));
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
