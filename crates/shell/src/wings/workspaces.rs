//! Workspace dots for one output. The active one is a wider pill.

use crate::shell::Shell;
use crate::widgets;
use gtk::prelude::*;
use niri_ipc::{Action, WorkspaceReferenceArg};
use std::cell::Cell;
use std::rc::Rc;

/// Fills `root`. The returned flag says if this output has workspaces.
pub fn build(shell: &Rc<Shell>, root: &gtk::Box, connector: Option<String>) -> Rc<Cell<bool>> {
    let has_any = Rc::new(Cell::new(false));
    let (root, niri, flag) = (root.clone(), shell.services.niri.clone(), has_any.clone());
    shell.services.niri.state.subscribe(move |s| {
        widgets::clear(&root);
        let mine: Vec<_> = s.workspaces.iter().filter(|w| w.output == connector).collect();
        flag.set(!mine.is_empty());
        for ws in mine {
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
            b.connect_clicked(move |_| {
                niri.action(Action::FocusWorkspace { reference: WorkspaceReferenceArg::Id(id) })
            });
            root.append(&b);
        }
    });
    has_any
}
