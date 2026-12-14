//! Screen capture: screenshots through niri's own screenshot UI, and screen and
//! sound recording. While recording, a red item in the island shows the time;
//! a click on it stops.

mod portal;
mod service;

use gtk::prelude::*;
use nirikara_core::module::Page;
use nirikara_core::{Ctx, Module, Registry, Shell, css, widgets};
use service::{Capture, Kind, Status};
use std::rc::{Rc, Weak};

pub const MODULE: Module = Module { id: "capture", title: "Screen Capture", icon: "camera-photo-symbolic", description: "A camera button in quick settings: screenshots, and screen or sound recordings.", start, prefs: |_| {} };

const PAGE: &str = "capture";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("capture/style.css"));
    let capture = Capture::new();

    // A camera button in the quick settings header opens the capture page. It
    // turns red while recording.
    let c = capture.clone();
    reg.quick_button(move |ctx| {
        let ctx = ctx.clone();
        let button = widgets::round_button("camera-photo-symbolic", "Screen Capture", move || ctx.show(PAGE));
        let b = button.clone();
        c.status.subscribe(move |s| match s.kind {
            Some(_) => b.add_css_class("destructive-action"),
            None => b.remove_css_class("destructive-action"),
        });
        button.upcast()
    });
    let (c, sh) = (capture.clone(), Rc::downgrade(shell));
    reg.page(PAGE, true, move |ctx| {
        let root = page(&c, &sh, ctx);
        Page { widget: root.upcast(), on_show: None, on_hide: None }
    });
    reg.gallery_story("Screen capture", |i| i.show(PAGE));

    // While recording: a red dot and the time, first in the island. A click stops.
    let c = capture.clone();
    reg.island_item(move |_| {
        let dot = gtk::Image::builder().icon_name("media-record-symbolic").css_classes(["error"]).build();
        let label = gtk::Label::builder().css_classes(["numeric"]).build();
        let content = gtk::Box::builder().spacing(4).build();
        content.append(&dot);
        content.append(&label);
        let item = gtk::Button::builder()
            .child(&content)
            .css_classes(["flat", "island-zone"])
            .tooltip_text("Stop recording")
            .visible(false)
            .build();
        let c2 = c.clone();
        item.connect_clicked(move |_| c2.stop());
        let i = item.clone();
        c.status.subscribe(move |s: &Status| {
            i.set_visible(s.kind.is_some());
            label.set_label(&time(s.secs));
        });
        item.upcast()
    });
}

/// Three round buttons, like the power menu: Screenshot, Record Screen, Record
/// Sound. While recording, its button turns red, shows the time and stops it.
fn page(capture: &Rc<Capture>, shell: &Weak<Shell>, ctx: &Ctx) -> gtk::Box {
    let row = gtk::Box::builder().spacing(14).css_classes(["island-page", "panel"]).build();
    let item = |icon: &str, label: &str| {
        let button = gtk::Button::builder().icon_name(icon).halign(gtk::Align::Center).css_classes(["circular", "capture-button"]).build();
        nirikara_core::widgets::name(&button, label);
        let caption = gtk::Label::builder().label(label).css_classes(["caption"]).build();
        let item = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        item.append(&button);
        item.append(&caption);
        row.append(&item);
        (button, caption)
    };

    let (shot, _) = item("camera-photo-symbolic", "Screenshot");
    let (ctx2, sh) = (ctx.clone(), shell.clone());
    shot.connect_clicked(move |_| {
        ctx2.collapse();
        let Some(shell) = sh.upgrade() else { return };
        if nirikara_core::is_fake() {
            return eprintln!("capture: screenshot (gallery: nothing taken)");
        }
        // After the island closed, so it is not in the picture.
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            shell.niri.action(niri_ipc::Action::Screenshot { show_pointer: false, path: None });
        });
    });

    for (kind, icon, label) in [(Kind::Screen, "media-record-symbolic", "Record Screen"), (Kind::Sound, "audio-input-microphone-symbolic", "Record Sound")] {
        let (button, caption) = item(icon, label);
        let (c, ctx) = (capture.clone(), ctx.clone());
        button.connect_clicked(move |_| {
            ctx.collapse();
            match c.status.get().kind == Some(kind) {
                true => c.stop(),
                false => c.start(kind),
            }
        });
        capture.status.subscribe(move |s| {
            let mine = s.kind == Some(kind);
            match mine {
                true => button.add_css_class("destructive-action"),
                false => button.remove_css_class("destructive-action"),
            }
            button.set_tooltip_text(mine.then_some("Stop"));
            button.set_sensitive(mine || (s.kind.is_none() && !s.asking));
            caption.set_label(&if mine { time(s.secs) } else { label.into() });
        });
    }
    row
}

/// "0:42", "12:05", "1:02:05".
fn time(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_reads_like_a_clock() {
        assert_eq!(super::time(42), "0:42");
        assert_eq!(super::time(725), "12:05");
        assert_eq!(super::time(3725), "1:02:05");
    }
}
