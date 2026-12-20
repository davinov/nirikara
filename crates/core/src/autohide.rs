//! Hiding a wing past its screen edge, shared by the dock and the workspaces:
//! the hide modes, the edge strip that shows it again, and the slide.

use crate::Observable;
use crate::layer;
use crate::prefs::Prefs;
use adw::prelude::*;
use gtk::gdk;
use gtk4_layer_shell::{Edge, LayerShell};
use nirikara_config::Config;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Thickness of the edge strip. Thinner, the pointer slips past it in a nested session.
pub const EDGE: i32 = 8;

/// A strip on the screen edge, under the wing, shown while the wing may hide: the
/// pointer on it shows the wing. The wing sets the strip's length.
#[derive(Clone)]
pub struct EdgeStrip {
    pub window: gtk::Window,
    /// The pointer is on the strip.
    pub hover: Rc<Observable<bool>>,
    edge: Edge,
    thickness: i32,
}

impl EdgeStrip {
    /// Anchored to `edges`: the strip runs along the first one, `thickness` thick.
    /// With one edge, it is centered along it; a second edge puts it in a corner.
    pub fn new(app: &adw::Application, monitor: &gdk::Monitor, edges: &[Edge], thickness: i32) -> Self {
        // Not anchored to opposite edges: a window that is not resizable would not stretch.
        let window = layer::window(app, monitor, edges, true);
        window.set_namespace(Some(layer::CATCHER_NAMESPACE));
        window.set_child(Some(&gtk::Box::builder().css_classes(["edge-strip"]).build()));
        let hover = Observable::new(false);
        let motion = gtk::EventControllerMotion::new();
        let h = hover.clone();
        motion.connect_enter(move |_, _, _| h.update(true));
        let h = hover.clone();
        motion.connect_leave(move |_| h.update(false));
        window.add_controller(motion);
        EdgeStrip { window, hover, edge: edges[0], thickness }
    }

    /// Shows the strip, `length` long along its edge, or hides it.
    pub fn show(&self, on: bool, length: i32) {
        if let Some(child) = self.window.child() {
            match matches!(self.edge, Edge::Left | Edge::Right) {
                true => child.set_size_request(self.thickness, length),
                false => child.set_size_request(length, self.thickness),
            }
        }
        self.window.set_visible(on);
    }
}

/// A wing's window parked past `edge`, or in place.
pub struct Parker {
    edge: Edge,
    /// Hidden: the window waits just past the edge. Its slide, while it moves.
    parked: Cell<bool>,
    slide: RefCell<Option<gtk::TickCallbackId>>,
    /// Whether windows stay clear of the wing, as last set.
    reserved: Cell<Option<bool>>,
}

impl Parker {
    pub fn new(edge: Edge) -> Self {
        Parker { edge, parked: Cell::new(false), slide: RefCell::default(), reserved: Cell::new(None) }
    }

    pub fn parked(&self) -> bool {
        self.parked.get()
    }

    /// Forgets the parking: the wing slid away itself (its glass pane hid).
    pub fn forget(&self) {
        self.parked.set(false);
    }

    /// Slides the window past the edge, or back. Only on a change: niri's events
    /// come often, and a slide started again on each one would never end.
    /// `done` runs once the window is out of sight.
    pub fn park(&self, window: &gtk::Window, hide: bool, attached: bool, done: impl FnOnce(&gtk::Window) + 'static) {
        if self.parked.replace(hide) == hide {
            return;
        }
        if let Some(id) = self.slide.take() {
            id.remove();
        }
        let slide = match hide {
            // The window stays mapped, out of sight: a new map would wait for the next frame.
            true => layer::slide_out(window, self.edge, done),
            // Quick: the pointer is waiting at the edge. A hidden wing has no frames:
            // it slides in by itself when it shows.
            false => window.get_visible().then(|| layer::slide_in_for(window, self.edge, attached, 0, 200_000.0)),
        };
        self.slide.replace(slide);
    }

    /// On: windows stay clear of the wing, like a panel.
    pub fn reserve(&self, window: &gtk::Window, on: bool) {
        if self.reserved.replace(Some(on)) == Some(on) {
            return;
        }
        match on {
            true => window.auto_exclusive_zone_enable(),
            false => window.set_exclusive_zone(-1),
        }
    }
}

/// One radio row per hide mode ("intellihide", "autohide", "never"), in a "Hiding"
/// group. `edge`: where the pointer shows the wing, as in "the left edge".
pub fn rows(p: &mut Prefs, current: &str, edge: &str, set: impl Fn(&mut Config, String) + 'static) {
    let modes = [
        ("intellihide", "Smart", format!("Hides while a window has the focus, shows at {edge}")),
        ("autohide", "Always", format!("Shows only at {edge} and in the overview")),
        ("never", "Never", "Always shown: windows stay clear of it".to_string()),
    ];
    let set = Rc::new(p.set(set));
    let mut first: Option<gtk::CheckButton> = None;
    for (mode, title, subtitle) in modes {
        let check = gtk::CheckButton::builder().active(current == mode).valign(gtk::Align::Center).build();
        check.set_group(first.as_ref());
        first.get_or_insert(check.clone());
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).activatable_widget(&check).build();
        row.add_prefix(&check);
        let set = set.clone();
        check.connect_toggled(move |c| {
            if c.is_active() {
                set(mode.to_string());
            }
        });
        p.row("shell", "Hiding", &row);
    }
}
