//! The full-width bar: over windows, the island's glass grows into a glass band
//! across the top edge, and shrinks back into the island when they go. It shows
//! while the window niri shows on the screen's workspace is maximized to the edges
//! (no gaps). Attached, the island and the top-right wing lose their own glass inside
//! it, so nothing is tinted twice.

use crate::island::Island;
use crate::layer::{self, Edge};
use crate::niri::NiriState;
use crate::shell::Shell;
use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::LayerShell;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Length of the grow and shrink. Keep in sync with `.bar-glass` in style.css.
const MOVE_MS: u64 = 350;

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

pub(crate) struct Bar {
    window: gtk::Window,
    glass: gtk::Box,
    /// The band under the glass: as tall as the island's reserved space.
    band: gtk::Box,
    /// This bar's start and end widths, under its own class.
    class: String,
    css: gtk::CssProvider,
    shell: Weak<Shell>,
    island: Weak<Island>,
    connector: String,
    /// The wings of this screen, with their edge. The top-right ones lose their glass
    /// inside the bar too; the ones that reserve space shrink the maximized size.
    wings: RefCell<Vec<(gtk::Window, Edge)>>,
    shown: Cell<bool>,
    me: Weak<Bar>,
}

impl Bar {
    /// Call it inside the screen's scope, before the island and the wings show: the
    /// bar is mapped first, so niri keeps it under them. It stays mapped, and only
    /// its glass hides: mapped again, it would go on top.
    pub fn new(shell: &Rc<Shell>, monitor: &gdk::Monitor, connector: String, island: &Rc<Island>) -> Rc<Self> {
        let window = layer::window(&shell.app, monitor, &[Edge::Top, Edge::Left, Edge::Right], true);
        // Resizable, so it takes the full width niri gives it.
        window.set_resizable(true);
        let class = format!("bar-{}", NEXT.get());
        NEXT.set(NEXT.get() + 1);
        let glass = gtk::Box::builder()
            .css_classes(["glass", "bar-glass", &class])
            // Centered in the full width, at its own size.
            .hexpand(true)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .visible(false)
            .build();
        // Empty and transparent while the glass hides: it takes no clicks then.
        let band = gtk::Box::builder().hexpand(true).build();
        band.append(&glass);
        window.set_child(Some(&band));
        let css = gtk::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        let this = Rc::new_cyclic(|me| Bar {
            window,
            glass,
            band,
            class,
            css,
            shell: Rc::downgrade(shell),
            island: Rc::downgrade(island),
            connector,
            wings: RefCell::default(),
            shown: Cell::new(false),
            me: me.clone(),
        });
        let b = this.me.clone();
        shell.niri.state.subscribe(move |_| {
            if let Some(b) = b.upgrade() {
                b.sync();
            }
        });
        let b = this.me.clone();
        shell.config.subscribe(move |_| {
            if let Some(b) = b.upgrade() {
                b.sync();
            }
        });
        let b = this.me.clone();
        island.busy.subscribe(move |_| {
            if let Some(b) = b.upgrade() {
                b.sync();
            }
        });
        this.window.present();
        this
    }

    pub fn destroy(&self) {
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_remove_provider_for_display(&display, &self.css);
        }
        self.window.destroy();
    }

    /// The wings, as they are now on this screen.
    pub fn set_wings(&self, wings: Vec<(gtk::Window, Edge)>) {
        self.wings.replace(wings);
        self.sync();
    }

    fn sync(&self) {
        let (Some(shell), Some(island)) = (self.shell.upgrade(), self.island.upgrade()) else { return };
        let config = shell.config.get().appearance;
        let state = shell.niri.state.get();
        let on = config.bar
            && !state.overview
            && island.idle()
            && self.maximized(&state, &island)
            && !shell.hides_for_fullscreen(&self.connector);
        let attached = config.attached;
        self.band.set_height_request(layer::GLASS_HEIGHT + if attached { 0 } else { layer::MARGIN });
        match attached {
            true => self.glass.add_css_class("attached"),
            false => self.glass.remove_css_class("attached"),
        }
        if self.shown.replace(on) == on {
            if on {
                // The attached switch, while shown.
                self.set_in_bar(&island, attached, attached);
            }
            return;
        }
        // From the island's glass to the full width, or back.
        self.css.load_from_string(&format!(
            ".{c} {{ min-width: {}px; }} .{c}.full {{ min-width: {}px; }}",
            island.glass_width(),
            self.window.width(),
            c = self.class
        ));
        if on {
            // The same shape as the island at first: the island's glass can go at once.
            self.glass.remove_css_class("full");
            self.glass.set_visible(true);
            self.set_in_bar(&island, attached, false);
            let b = self.me.clone();
            // After its first frame, so the glass grows from the island's width.
            glib::timeout_add_local_once(Duration::from_millis(30), move || {
                if let Some(b) = b.upgrade().filter(|b| b.shown.get()) {
                    b.glass.add_css_class("full");
                }
            });
            // The wings keep their glass until the bar reaches them.
            let b = self.me.clone();
            glib::timeout_add_local_once(Duration::from_millis(MOVE_MS), move || {
                let Some(b) = b.upgrade().filter(|b| b.shown.get()) else { return };
                if let Some(i) = b.island.upgrade() {
                    b.set_in_bar(&i, attached, attached);
                }
            });
            return;
        }
        self.glass.remove_css_class("full");
        // An opening page needs the island's glass now; otherwise it comes back
        // once the bar is the island's size again.
        self.set_in_bar(&island, island.idle() && attached, false);
        let b = self.me.clone();
        glib::timeout_add_local_once(Duration::from_millis(MOVE_MS), move || {
            let Some(b) = b.upgrade().filter(|b| !b.shown.get()) else { return };
            b.glass.set_visible(false);
            if let Some(i) = b.island.upgrade() {
                b.set_in_bar(&i, false, false);
            }
        });
    }

    /// The island and the wings lose their own glass (`island`, `wings`), or get it back.
    fn set_in_bar(&self, island: &Island, island_in: bool, wings_in: bool) {
        island.set_in_bar(island_in);
        for (w, _) in self.wings.borrow().iter().filter(|(_, e)| *e == Edge::Right) {
            if let Some(child) = w.child() {
                match wings_in {
                    true => child.add_css_class("in-bar"),
                    false => child.remove_css_class("in-bar"),
                }
            }
        }
    }

    /// Whether the window niri shows on this screen's workspace is maximized to the edges.
    /// niri gives no such flag, but such a window fills the screen exactly, but for what
    /// the shell reserves: niri's gaps and struts do not apply to it. A column always
    /// keeps its gaps.
    fn maximized(&self, state: &NiriState, island: &Island) -> bool {
        let connector = self.connector.as_str();
        let Some(ws) = state.workspaces.iter().find(|w| w.is_active && w.output.as_deref() == Some(connector)) else {
            return false;
        };
        let Some(win) = state.windows.iter().find(|w| Some(w.id) == ws.active_window_id) else { return false };
        let Some((sw, sh)) = layer::screen_size(connector) else { return false };
        let island = island.surface.as_ref().map(|s| (s.window.clone(), Edge::Top));
        let wings = self.wings.borrow();
        let panes = island.iter().chain(wings.iter());
        let reserved = |edge| panes.clone().filter(|(_, e)| *e == edge).map(|(w, e)| reserve(w, *e)).sum::<i32>();
        let free = (sw - reserved(Edge::Left) - reserved(Edge::Right), sh - reserved(Edge::Top) - reserved(Edge::Bottom));
        fills(win.size, (f64::from(free.0), f64::from(free.1)))
    }
}

/// The space `window` takes from the windows on its `edge`: its exclusive zone and its
/// margin there, like niri counts them.
fn reserve(window: &gtk::Window, edge: Edge) -> i32 {
    let zone = window.exclusive_zone();
    if window.is_visible() && zone > 0 { zone + window.margin(edge) } else { 0 }
}

/// A tile of `size` in a free space of `free`: the same size, but for 2 px of rounding
/// (a fractional scale rounds the screen and the window apart).
fn fills(size: (f64, f64), free: (f64, f64)) -> bool {
    (size.0 - free.0).abs() <= 2.0 && (size.1 - free.1).abs() <= 2.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn maximized_tiles_fill_the_free_space() {
        // 1645x1028 at scale 1.75, minus the island's 34 px band.
        let free = (1645.0, 994.0);
        // Maximized to the edges: rounded one pixel over.
        assert!(super::fills((1646.29, 994.86), free));
        // A maximized column keeps its 16 px gaps; a fullscreen window covers the band.
        assert!(!super::fills((1614.29, 974.0), free));
        assert!(!super::fills((1646.29, 1029.14), free));
    }
}
