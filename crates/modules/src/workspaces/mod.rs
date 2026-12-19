//! Workspaces: a vertical glass pane on the left edge, stacked like niri's.
//! One dot per workspace of the screen; the active one is taller.
//! It hides like the dock: past the left edge, while a window has the focus.

use adw::prelude::*;
use gtk::glib;
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use niri_ipc::{Action, Workspace, WorkspaceReferenceArg};
use nirikara_core::autohide::{self, EdgeStrip, Parker};
use nirikara_core::knobs::spin;
use nirikara_core::layer::{self, Side};
use nirikara_core::niri::NiriState;
use nirikara_core::prefs::{Prefs, switch_row};
use nirikara_core::{Module, Registry, Shell, css, widgets, wings};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

pub const MODULE: Module = Module { id: "workspaces", title: "Workspaces", icon: "view-paged-symbolic", description: "The workspaces of each screen, in a wing on the left edge.", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("workspaces/style.css"));
    if nirikara_core::is_fake() {
        gallery(shell, reg);
    }
    // Each screen's left-edge strip, made before its wing.
    let edges: Rc<RefCell<HashMap<String, EdgeStrip>>> = Rc::default();
    let (e, app) = (edges.clone(), shell.app.clone());
    reg.screen_windows(move |monitor| {
        let Some(connector) = monitor.connector() else { return vec![] };
        let strip = EdgeStrip::new(&app, monitor, &[Edge::Left], autohide::EDGE);
        let window = strip.window.clone();
        e.borrow_mut().insert(connector.to_string(), strip);
        vec![window]
    });
    reg.wing(Side::Left, move |ctx| {
        let root = wings::glass();
        root.set_orientation(gtk::Orientation::Vertical);
        root.add_css_class("workspaces");
        let (r, niri, connector) = (root.clone(), ctx.shell.niri.clone(), ctx.connector.clone());
        // Hidden when niri gives no workspaces for this screen.
        ctx.shell.niri.state.subscribe(move |s| {
            widgets::clear(&r);
            let mine: Vec<_> = s.workspaces.iter().filter(|w| w.output == connector).collect();
            r.set_visible(!mine.is_empty());
            for ws in mine {
                r.append(&dot(&niri, ws));
            }
        });
        // Scroll over the wing: the next or previous workspace of this screen.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
        let (shell, connector) = (Rc::downgrade(&ctx.shell), ctx.connector.clone());
        scroll.connect_scroll(move |_, _, dy| {
            let Some(s) = shell.upgrade() else { return gtk::glib::Propagation::Proceed };
            if !s.config.get().workspaces.scroll || dy == 0.0 {
                return gtk::glib::Propagation::Proceed;
            }
            let state = s.niri.state.get();
            let mut mine: Vec<_> = state.workspaces.iter().filter(|w| w.output == connector).collect();
            mine.sort_by_key(|w| w.idx);
            if let Some(i) = mine.iter().position(|w| w.is_active) {
                let next = if dy > 0.0 { i + 1 } else { i.wrapping_sub(1) };
                if let Some(ws) = mine.get(next) {
                    s.niri.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(ws.id) });
                }
            }
            gtk::glib::Propagation::Stop
        });
        root.add_controller(scroll);
        let edge = ctx.connector.as_ref().and_then(|c| edges.borrow().get(c).cloned());
        Hider::start(&ctx.shell, ctx.connector.clone(), edge, &root);
        root.upcast()
    });
}

/// Hides one screen's wing past the left edge. The dock's hiding, without its menus and drags.
struct Hider {
    shell: Rc<Shell>,
    /// `None` in the gallery.
    connector: Option<String>,
    edge: Option<EdgeStrip>,
    glass: gtk::Box,
    parker: Parker,
    /// The pointer is over the wing.
    inside: Cell<bool>,
    /// Shown by the left edge, until the pointer leaves both the edge and the wing.
    revealed: Cell<bool>,
    attached: Cell<Option<bool>>,
}

impl Hider {
    fn start(shell: &Rc<Shell>, connector: Option<String>, edge: Option<EdgeStrip>, glass: &gtk::Box) {
        let h = Rc::new(Hider {
            shell: shell.clone(),
            connector,
            edge,
            glass: glass.clone(),
            parker: Parker::new(Edge::Left),
            inside: Cell::new(false),
            revealed: Cell::new(false),
            attached: Cell::new(None),
        });
        let motion = gtk::EventControllerMotion::new();
        let w = Rc::downgrade(&h);
        motion.connect_enter(move |_, _, _| {
            if let Some(h) = w.upgrade() {
                h.inside.set(true);
            }
        });
        let w = Rc::downgrade(&h);
        motion.connect_leave(move |_| {
            if let Some(h) = w.upgrade() {
                h.inside.set(false);
                h.hide_later();
            }
        });
        glass.add_controller(motion);
        // The window exists once the wing holds the glass pane: then it can move.
        let w = Rc::downgrade(&h);
        glass.connect_realize(move |_| {
            let Some(h) = w.upgrade() else { return };
            // With the keyboard (Ctrl+Alt+Tab), the wing shows.
            if let Some(win) = h.window() {
                let w = Rc::downgrade(&h);
                win.connect_is_active_notify(move |_| {
                    if let Some(h) = w.upgrade() {
                        h.refresh();
                    }
                });
            }
            h.refresh();
        });
        let c = h.clone();
        shell.niri.state.subscribe(move |_| c.refresh());
        let c = h.clone();
        shell.config.subscribe(move |_| c.refresh());
        if let Some(edge) = &h.edge {
            let c = h.clone();
            edge.hover.subscribe(move |&on| match on {
                true => {
                    c.revealed.set(true);
                    c.refresh();
                }
                false => c.hide_later(),
            });
        }
    }

    /// The wing's layer window. None in the gallery, or before the wing holds it.
    fn window(&self) -> Option<gtk::Window> {
        self.connector.as_ref()?;
        self.glass.root().and_downcast::<gtk::Window>()
    }

    /// After a moment, forgets the edge's reveal unless the pointer is on the wing or the edge.
    fn hide_later(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(400), move || {
            let Some(h) = w.upgrade() else { return };
            if h.inside.get() || h.edge.as_ref().is_some_and(|e| e.hover.get()) {
                return;
            }
            h.revealed.set(false);
            h.refresh();
        });
    }

    fn refresh(self: &Rc<Self>) {
        let Some(connector) = &self.connector else { return };
        let state = self.shell.niri.state.get();
        let config = self.shell.config.get();
        let count = state.workspaces.iter().filter(|w| w.output.as_ref() == Some(connector)).count();
        if count == 0 {
            // Empty, the wing slides it away itself, and back in when it fills again.
            self.parker.forget();
        }
        // Over a fullscreen window, the wing hides and shows at the edge, above it.
        let full = self.shell.hides_for_fullscreen(connector);
        let layer = if full { Layer::Overlay } else { Layer::Top };
        for w in self.window().into_iter().chain(self.edge.as_ref().map(|e| e.window.clone())) {
            if w.layer() != layer {
                w.set_layer(layer);
            }
        }
        let hide = &config.workspaces.hide;
        let hides = full
            || match hide.as_str() {
                "never" => false,
                "autohide" => true,
                _ => covered(&state, connector),
            };
        let focused = self.window().is_some_and(|w| w.is_active());
        let shown = !hides || state.overview || self.revealed.get() || self.inside.get() || focused;
        if let Some(e) = &self.edge {
            e.show(count > 0 && hides, wing_height(count));
        }
        // The attached switch moves the margins: park again once it is done (150 ms).
        let attached = config.appearance.attached;
        if self.attached.replace(Some(attached)).is_some_and(|a| a != attached) && self.parker.parked() {
            self.parker.forget();
            let w = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(200), move || {
                if let Some(h) = w.upgrade() {
                    h.refresh();
                }
            });
            return;
        }
        if let Some(w) = self.window() {
            self.parker.park(&w, !shown, attached, |_| {});
            self.parker.reserve(&w, hide == "never");
        }
    }
}

/// Whether the focused window is on this screen's active workspace and reaches the
/// left edge. Without its place (niri 26.04 gives none for tiled windows), the focus alone counts.
fn covered(state: &NiriState, connector: &str) -> bool {
    let Some(ws) = state.workspaces.iter().find(|w| w.is_active && w.output.as_deref() == Some(connector)) else {
        return false;
    };
    let Some(window) = state.windows.iter().find(|w| w.is_focused && w.workspace_id == Some(ws.id)) else {
        return false;
    };
    let Some((x, _)) = window.pos else { return true };
    x < f64::from(WING_WIDTH + 2 * layer::MARGIN)
}

/// The wing's width. Keep in sync with style.css.
const WING_WIDTH: i32 = 32;

/// The wing's height with `count` workspaces, from style.css: padding, dots and
/// their margins, the active dot taller.
fn wing_height(count: usize) -> i32 {
    20 + count as i32 * 14 + 18
}

fn prefs(p: &mut Prefs) {
    let row = switch_row("Scroll to Switch", p.config.workspaces.scroll, p.set(|c, on: bool| c.workspaces.scroll = on));
    row.set_subtitle("Scrolling over the workspaces goes to the next or previous one");
    p.row("shell", "Behavior", &row);
    autohide::rows(p, &p.config.workspaces.hide.clone(), "the left edge", |c, mode| c.workspaces.hide = mode);
}

fn dot(niri: &Rc<nirikara_core::niri::Niri>, ws: &Workspace) -> gtk::Button {
    let b = gtk::Button::builder().css_classes(["ws"]).halign(gtk::Align::Center).build();
    if let Some(name) = &ws.name {
        b.set_tooltip_text(Some(name));
    }
    nirikara_core::widgets::name(&b, &ws.name.clone().unwrap_or_else(|| format!("Workspace {}", ws.idx)));
    if ws.is_active {
        b.add_css_class("active");
    }
    if ws.is_urgent {
        b.add_css_class("urgent");
    }
    let (niri, id) = (niri.clone(), ws.id);
    b.connect_clicked(move |_| niri.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(id) }));
    b
}

/// Gallery: `count` workspaces on the gallery's screen (no connector), the first one active.
fn workspaces(count: u8) -> NiriState {
    let ws = |idx: u8| Workspace {
        id: idx.into(),
        idx,
        name: None,
        output: None,
        is_urgent: false,
        is_active: idx == 1,
        is_focused: idx == 1,
        active_window_id: None,
    };
    NiriState { workspaces: (1..=count).map(ws).collect(), ..Default::default() }
}

fn gallery(shell: &Rc<Shell>, reg: &mut Registry) {
    shell.niri.state.set(workspaces(4));
    let niri = shell.niri.state.clone();
    // Only the workspaces: other modules fake the rest of the state (the dock's windows).
    let row = spin("Workspaces", 0.0, 9.0, 1.0, 4.0, move |v| {
        let mut s = niri.get();
        s.workspaces = workspaces(v as u8).workspaces;
        niri.update(s);
    });
    reg.gallery_row("shell", "Wings", &row);
}
