//! Workspaces: a vertical pill on the left edge, stacked like niri's.
//! One dot per workspace of the screen; the active one is taller.

use adw::prelude::*;
use niri_ipc::{Action, Workspace, WorkspaceReferenceArg};
use niri_shell_core::knobs::spin;
use niri_shell_core::layer::Side;
use niri_shell_core::niri::NiriState;
use niri_shell_core::{Module, Registry, Shell, css, widgets, wings};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "workspaces", title: "Workspaces", start, prefs };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("workspaces/style.css"));
    if niri_shell_core::is_fake() {
        gallery(shell, reg);
    }
    reg.wing(Side::Left, |ctx| {
        let root = wings::pill();
        root.set_orientation(gtk::Orientation::Vertical);
        root.add_css_class("workspaces");
        let (r, niri, config, connector) =
            (root.clone(), ctx.shell.niri.clone(), ctx.shell.config.clone(), ctx.connector.clone());
        // Hidden when disabled in the config or when niri gives no workspaces.
        ctx.shell.niri.state.subscribe(move |s| {
            widgets::clear(&r);
            let mine: Vec<_> = s.workspaces.iter().filter(|w| w.output == connector).collect();
            r.set_visible(config.get().wings.workspaces && !mine.is_empty());
            for ws in mine {
                r.append(&dot(&niri, ws));
            }
        });
        let r = root.clone();
        ctx.shell.config.subscribe(move |c| r.set_visible(c.wings.workspaces && r.first_child().is_some()));
        root.upcast()
    });
}

fn dot(niri: &Rc<niri_shell_core::niri::Niri>, ws: &Workspace) -> gtk::Button {
    let b = gtk::Button::builder().css_classes(["ws"]).halign(gtk::Align::Center).build();
    if let Some(name) = &ws.name {
        b.set_tooltip_text(Some(name));
    }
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

fn prefs(p: &mut niri_shell_core::prefs::Prefs) {
    let row = niri_shell_core::prefs::switch_row(
        "Workspaces",
        p.config.wings.workspaces,
        p.set(|c, on: bool| c.wings.workspaces = on),
    );
    p.row("shell", "Wings", &row);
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
    NiriState { workspaces: (1..=count).map(ws).collect(), focused_output: None }
}

fn gallery(shell: &Rc<Shell>, reg: &mut Registry) {
    shell.niri.state.set(workspaces(4));
    let niri = shell.niri.state.clone();
    let row = spin("Workspaces", 0.0, 9.0, 1.0, 4.0, move |v| niri.update(workspaces(v as u8)));
    reg.gallery_row("shell", "Wings", &row);
}
