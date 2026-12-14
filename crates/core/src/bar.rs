//! The full-width bar: over windows, the island's glass grows into a glass band
//! across the top edge, and shrinks back into the island when they go. It shows
//! while the window niri shows on the screen's workspace is maximized. Attached, the island and the top-right wing lose their own glass inside
//! it, so nothing is tinted twice.

use crate::island::Island;
use crate::layer::{self, Edge};
use crate::niri::NiriState;
use crate::shell::Shell;
use gtk::prelude::*;
use gtk::{gdk, glib};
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
    /// The top-right wings: they lose their glass inside the bar too.
    wings: RefCell<Vec<gtk::Window>>,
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

    /// The top-right wings, as they are now on this screen.
    pub fn set_wings(&self, wings: Vec<gtk::Window>) {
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
            && maximized(&state, &self.connector)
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
        for w in self.wings.borrow().iter() {
            if let Some(child) = w.child() {
                match wings_in {
                    true => child.add_css_class("in-bar"),
                    false => child.remove_css_class("in-bar"),
                }
            }
        }
    }
}

/// Whether the active window of the active workspace on `connector` is maximized.
/// niri gives no such flag: its tile fills the screen, but for the gaps and the bar.
fn maximized(state: &NiriState, connector: &str) -> bool {
    let Some(ws) = state.workspaces.iter().find(|w| w.is_active && w.output.as_deref() == Some(connector)) else {
        return false;
    };
    let Some(win) = state.windows.iter().find(|w| Some(w.id) == ws.active_window_id) else { return false };
    let Some((sw, sh)) = layer::screen_size(connector) else { return false };
    fills(win.size, (f64::from(sw), f64::from(sh)))
}

/// A tile of `size` on a screen of `screen`: 95 % of its width (gaps aside) and 90 % of
/// its height (the island's band aside). A 3/4 column stays under.
fn fills(size: (f64, f64), screen: (f64, f64)) -> bool {
    size.0 >= screen.0 * 0.95 && size.1 >= screen.1 * 0.9
}

#[cfg(test)]
mod tests {
    #[test]
    fn maximized_tiles_fill_the_screen() {
        let screen = (1920.0, 1080.0);
        // Maximized to the edges, below the island's band.
        assert!(super::fills((1920.0, 1046.0), screen));
        // A maximized column, with 16 px gaps.
        assert!(super::fills((1888.0, 1014.0), screen));
        // A 3/4 column, and a full-width window that is not full height.
        assert!(!super::fills((1432.0, 1014.0), screen));
        assert!(!super::fills((1920.0, 600.0), screen));
    }
}
