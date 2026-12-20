//! Clipboard manager: an island page with the last copies (text and images).
//! Open it with the `clipboard` action (Mod+V in contrib/niri.kdl). The history
//! stays in memory, and copies marked secret by password managers are skipped.

mod gallery;
mod history;
mod page;

use adw::prelude::*;
use history::History;
use nirikara_core::module::Page;
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "clipboard", title: "Clipboard", icon: "edit-paste-symbolic", description: "Keeps what you copy and lets you paste it again from a page in the island.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("clipboard/style.css"));
    let history = History::new();
    if nirikara_core::is_fake() {
        gallery::add(&history, reg);
    }
    reg.page("clipboard", true, move |ctx| {
        let page = page::Page::new(&history, ctx.island.clone());
        let p = page.clone();
        Page { widget: page.root.clone().upcast(), on_show: Some(Box::new(move || p.reset())), on_hide: None }
    });
    reg.find_page("Clipboard History", "copy paste", "edit-paste-symbolic", "clipboard");
    reg.gallery_story("Clipboard", |i| i.show("clipboard"));
}
