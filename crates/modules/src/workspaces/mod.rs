//! Workspaces: a vertical glass pane on the left edge, stacked like niri's.
//! One dot per workspace of the screen; the active one is taller.

use adw::prelude::*;
use niri_ipc::{Action, Workspace, WorkspaceReferenceArg};
use nirikara_core::knobs::spin;
use nirikara_core::layer::Side;
use nirikara_core::niri::NiriState;
use nirikara_core::prefs::{Prefs, switch_row};
use nirikara_core::{Module, Registry, Shell, css, widgets, wings};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "workspaces", title: "Workspaces", icon: "view-paged-symbolic", description: "The workspaces of each screen, in a wing on the left edge.", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("workspaces/style.css"));
    if nirikara_core::is_fake() {
        gallery(shell, reg);
    }
    reg.wing(Side::Left, |ctx| {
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
        root.upcast()
    });
}

fn prefs(p: &mut Prefs) {
    let row = switch_row("Scroll to Switch", p.config.workspaces.scroll, p.set(|c, on: bool| c.workspaces.scroll = on));
    row.set_subtitle("Scrolling over the workspaces goes to the next or previous one");
    p.row("shell", "Behavior", &row);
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
