//! Clipboard manager: an island page with the last copies (text and images).
//! Open it with the `clipboard` action (Mod+V in contrib/niri.kdl). The history
//! stays in memory, and copies marked secret by password managers are skipped.

mod history;
mod page;

use adw::prelude::*;
use gtk::{gdk, glib};
use history::{Entry, History};
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use nirikara_core::module::Page;
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "clipboard", title: "Clipboard", icon: "edit-paste-symbolic", description: "Keeps what you copy and lets you paste it again from a page in the island.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("clipboard/style.css"));
    let history = History::new();
    if nirikara_core::is_fake() {
        gallery(&history, reg);
    }
    reg.page("clipboard", true, move |ctx| {
        let page = page::Page::new(&history, ctx.island.clone());
        let p = page.clone();
        Page { widget: page.root.clone().upcast(), on_show: Some(Box::new(move || p.reset())), on_hide: None }
    });
    reg.gallery_story("Clipboard", |i| i.show("clipboard"));
}

/// Gallery: a Clipboard section. Off means wl-clipboard is missing.
fn gallery(history: &Rc<History>, reg: &mut Registry) {
    let row = section("Clipboard");
    let copies = switch_row("Sample Copies", true);
    row.add_row(&copies);
    let (r, c, h) = (row.clone(), copies.clone(), history.clone());
    let apply: Apply = Rc::new(move || {
        h.missing.update(!r.enables_expansion());
        h.clear();
        h.pinned.set(Vec::new());
        if r.enables_expansion() && c.is_active() {
            sample(&h);
            h.toggle_pin(&Entry::Text("cargo run -p nirikara-gallery".into()));
        }
    });
    apply();
    on_enable(&row, &apply);
    on_switch(&copies, &apply);
    reg.gallery_row("hardware", "", &row);
}

/// Gallery: a few copies, and an image.
fn sample(history: &History) {
    let (w, h) = (160usize, 90usize);
    let mut pixels = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            pixels.extend([(x * 255 / w) as u8, 80, (y * 255 / h) as u8]);
        }
    }
    let bytes = glib::Bytes::from_owned(pixels);
    let texture = gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8, &bytes, w * 3).upcast();
    for entry in [
        Entry::Image { mime: "image/png".into(), bytes, texture },
        Entry::Text("cargo run -p nirikara-gallery".into()),
        Entry::Text("https://github.com/YaLTeR/niri/wiki/Configuration:-Layer-Rules".into()),
        Entry::Text("Meeting moved to 15:30. The room is the same, but bring the slides on a USB stick: the projector has no network.".into()),
        Entry::Text("fn main() {\n    println!(\"hello\");\n}".into()),
    ]
    .into_iter()
    .rev()
    {
        history.push(entry);
    }
}
