//! While a window is fullscreen, the island and the wings slide away. The
//! pointer on the top edge, above the island or a top corner wing, brings them
//! back, above the window, until it leaves them. The island also comes back while it shows something (OSD, popup, page).
//! The dock and the workspaces do the same on their own (see autohide.rs).

use crate::autohide::{EdgeStrip, Parker};
use crate::island::Island;
use crate::layer::Edge;
use crate::shell::Shell;
use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4_layer_shell::{Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Height of a reveal zone.
const EDGE: i32 = 4;

/// A glass pane that hides: its window, and its slide past the edge.
struct Pane {
    window: gtk::Window,
    /// Set for the island's pane: the island picks its own layer.
    island: Option<Weak<Island>>,
    motion: gtk::EventControllerMotion,
    /// Its reveal zone on the top edge, above the window: for the panes on the top
    /// edge (the island, the top corner wings).
    zone: EdgeStrip,
    parker: Parker,
}

/// One screen's hider.
pub(crate) struct Hider {
    shell: Weak<Shell>,
    connector: String,
    island: Weak<Island>,
    /// For the reveal zones.
    app: adw::Application,
    monitor: gdk::Monitor,
    /// The island and the wings, without the dock and the workspaces.
    panes: RefCell<Vec<Pane>>,
    /// The pointer came by the edge: shown until it leaves the panes and the edge.
    revealed: Cell<bool>,
    me: Weak<Hider>,
}

impl Hider {
    /// Call it inside the screen's scope: its subscriptions end with it.
    pub fn new(shell: &Rc<Shell>, monitor: &gdk::Monitor, connector: String, island: &Rc<Island>) -> Rc<Self> {
        let this = Rc::new_cyclic(|me| Hider {
            shell: Rc::downgrade(shell),
            connector,
            island: Rc::downgrade(island),
            app: shell.app.clone(),
            monitor: monitor.clone(),
            panes: RefCell::default(),
            revealed: Cell::new(false),
            me: me.clone(),
        });
        let h = this.me.clone();
        island.busy.subscribe(move |_| {
            if let Some(h) = h.upgrade() {
                h.sync();
            }
        });
        let h = this.me.clone();
        shell.niri.state.subscribe(move |_| {
            if let Some(h) = h.upgrade() {
                h.sync();
            }
        });
        let h = this.me.clone();
        shell.config.subscribe(move |_| {
            if let Some(h) = h.upgrade() {
                h.sync();
            }
        });
        this
    }

    pub fn destroy(&self) {
        self.panes.borrow().iter().for_each(Pane::destroy);
    }

    /// The wings' windows, as they are now on this screen. The island comes first.
    pub fn set_panes(&self, wings: Vec<(gtk::Window, Edge)>) {
        let island = self.island.upgrade().and_then(|i| i.surface.as_ref().map(|s| s.window.clone()));
        let mut old = self.panes.take();
        let panes = island
            .map(|w| (w, Edge::Top))
            .into_iter()
            .chain(wings)
            .enumerate()
            .map(|(i, (window, edge))| match old.iter().position(|p| p.window == window) {
                // Kept: it keeps its pointer watch.
                Some(at) => old.swap_remove(at),
                None => self.watch(window, edge, (i == 0).then(|| self.island.clone())),
            })
            .collect();
        // The panes left in `old` are gone: their windows are destroyed, not their zones.
        old.iter().for_each(Pane::destroy);
        self.panes.replace(panes);
        self.sync();
    }

    /// A pane, with a pointer watch: leaving it hides the panes again.
    fn watch(&self, window: gtk::Window, edge: Edge, island: Option<Weak<Island>>) -> Pane {
        let motion = gtk::EventControllerMotion::new();
        let h = self.me.clone();
        motion.connect_leave(move |_| {
            if let Some(h) = h.upgrade() {
                h.hide_later();
            }
        });
        window.add_controller(motion.clone());
        // Every pane here is on the top edge; the corner wings leave past the side.
        let zone = self.zone(edge);
        Pane { window, island, motion, zone, parker: Parker::new(edge) }
    }

    /// A reveal zone on the top edge, above the pane that leaves past `edge`.
    fn zone(&self, edge: Edge) -> EdgeStrip {
        // A corner wing leaves past the side edge: its zone is in the corner.
        let edges: &[Edge] = match edge {
            Edge::Right => &[Edge::Top, Edge::Right],
            Edge::Left => &[Edge::Top, Edge::Left],
            _ => &[Edge::Top],
        };
        let zone = EdgeStrip::new(&self.app, &self.monitor, edges, EDGE);
        zone.window.set_layer(Layer::Overlay);
        let h = self.me.clone();
        zone.hover.subscribe(move |&on| {
            let Some(h) = h.upgrade() else { return };
            match on {
                true => {
                    h.revealed.set(true);
                    h.sync();
                }
                false => h.hide_later(),
            }
        });
        zone
    }

    fn pointer_inside(&self) -> bool {
        let inside = |p: &Pane| p.motion.contains_pointer() || p.zone.hover.get();
        self.panes.borrow().iter().any(inside)
    }

    /// After a moment, forgets the edge's reveal unless the pointer is back.
    fn hide_later(&self) {
        let h = self.me.clone();
        glib::timeout_add_local_once(Duration::from_millis(400), move || {
            let Some(h) = h.upgrade() else { return };
            if !h.pointer_inside() {
                h.revealed.set(false);
            }
            h.sync();
        });
    }

    fn sync(&self) {
        let Some(shell) = self.shell.upgrade() else { return };
        let on = shell.hides_for_fullscreen(&self.connector);
        if !on {
            self.revealed.set(false);
        }
        // The pointer alone does not count: it may rest where a pane was when the window went fullscreen.
        let all = !on || self.revealed.get();
        let busy = self.island.upgrade().is_some_and(|i| i.busy.get());
        let attached = shell.config.get().appearance.attached;
        for p in self.panes.borrow().iter() {
            // The OSD or a popup brings back the island only.
            let show = all || (busy && p.island.is_some());
            p.place(show, on, attached);
            p.sync_zone(on);
        }
    }
}

impl Pane {
    /// Over a fullscreen window, the zone shows above the pane, as wide as it.
    fn sync_zone(&self, fullscreen: bool) {
        let width = self.window.width();
        self.zone.show(fullscreen && self.window.get_visible() && width > 0, width);
    }

    fn destroy(&self) {
        self.zone.window.destroy();
    }

    /// Slides the pane in or out when `show` changes. Shown over a fullscreen
    /// window, it is above it; hidden, it goes back to the top layer once out of
    /// sight, so a wing that shows by itself stays under the window.
    fn place(&self, show: bool, fullscreen: bool, attached: bool) {
        if show {
            raise(&self.window, self.island.as_ref(), fullscreen);
        }
        let island = self.island.clone();
        self.parker.park(&self.window, !show, attached, move |w| raise(w, island.as_ref(), false));
    }
}

/// Puts a pane above fullscreen windows (the overlay layer), or back on the top layer.
fn raise(window: &gtk::Window, island: Option<&Weak<Island>>, over: bool) {
    match island {
        Some(i) => {
            if let Some(i) = i.upgrade() {
                i.set_raised(over);
            }
        }
        None => {
            let layer = if over { Layer::Overlay } else { Layer::Top };
            if window.layer() != layer {
                window.set_layer(layer);
            }
        }
    }
}
