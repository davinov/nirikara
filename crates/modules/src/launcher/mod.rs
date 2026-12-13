//! App launcher: an island page. Type to filter, Enter or click to start.

mod page;

use gtk::prelude::*;
use niri_shell_core::module::Page;
use niri_shell_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "launcher", title: "App Launcher", icon: "view-app-grid-symbolic", description: "Opens apps from a search page in the island.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("launcher/style.css"));
    reg.page("launcher", true, |ctx| {
        let launcher = page::Launcher::new(ctx.island.clone());
        let l = launcher.clone();
        Page {
            widget: launcher.root.clone().upcast(),
            on_show: Some(Box::new(move || {
                l.reset();
                l.focus();
            })),
            on_hide: None,
        }
    });
    reg.gallery_story("Launcher", |i| i.show("launcher"));
}
