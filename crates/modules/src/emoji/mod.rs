//! Emoji picker: GTK's own emoji chooser, opened from an island page.
//! Open it with the `emoji` action (Mod+Period in contrib/niri.kdl). GTK keeps
//! the recent emoji itself. A pick is copied with `wl-copy`, and typed in the
//! focused window with `wtype` when it is installed.

use gtk::{glib, prelude::*};
use nirikara_core::module::Page;
use nirikara_core::{Module, Registry, Shell, cmd};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

pub const MODULE: Module = Module { id: "emoji", title: "Emoji", icon: "face-smile-symbolic", description: "Picks an emoji from a page in the island, and copies or types it.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.page("emoji", true, move |ctx| {
        // The chooser is a popover: it hangs from this empty page.
        let root = gtk::Box::builder().width_request(360).css_classes(["island-page"]).build();
        let chooser = gtk::EmojiChooser::builder().has_arrow(false).position(gtk::PositionType::Bottom).build();
        chooser.set_parent(&root);
        let open = Rc::new(Cell::new(false));

        let island = ctx.island.clone();
        chooser.connect_emoji_picked(move |_, text| {
            if let Some(i) = island.upgrade() {
                i.collapse();
            }
            pick(text.to_string());
        });
        // Escape or a click outside closes the chooser: close the page too.
        let (island, o) = (ctx.island.clone(), open.clone());
        chooser.connect_closed(move |_| {
            if o.replace(false)
                && let Some(i) = island.upgrade()
            {
                i.collapse();
            }
        });

        let (c, o) = (chooser.clone(), open.clone());
        let on_show = move || {
            o.set(true);
            c.popup();
        };
        let (c, o) = (chooser.clone(), open);
        let on_hide = move || {
            o.set(false);
            c.popdown();
        };
        Page { widget: root.upcast(), on_show: Some(Box::new(on_show)), on_hide: Some(Box::new(on_hide)) }
    });
    reg.gallery_story("Emoji", |i| i.show("emoji"));
}

/// Copies the emoji, then types it if `wtype` is there.
fn pick(text: String) {
    cmd::spawn(&["wl-copy", "--", &text]);
    if glib::find_program_in_path("wtype").is_none() {
        return;
    }
    // shortcut: a fixed wait for niri to give the focus back to the window; wait on a focus event if it types too early.
    glib::timeout_add_local_once(Duration::from_millis(150), move || cmd::spawn(&["wtype", "--", &text]));
}
