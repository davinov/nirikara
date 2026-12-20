//! Screenshots, through niri: a region (niri's own screenshot UI), the screen
//! or the focused window. niri copies them to the clipboard and saves them to
//! its `screenshot-path`.

use gtk::prelude::*;
use niri_ipc::Action;
use nirikara_core::module::Page;
use nirikara_core::{Ctx, Module, Registry, Shell, css, widgets};
use std::rc::{Rc, Weak};

pub const MODULE: Module = Module { id: "screenshots", title: "Screenshots", icon: "camera-photo-symbolic", description: "A camera button in quick settings: a screenshot of a region, the screen or a window.", start, prefs: |_| {} };

const PAGE: &str = "screenshots";

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("screenshots/style.css"));
    // A camera button in the quick settings header opens the screenshot page.
    reg.quick_button(|ctx| {
        let ctx = ctx.clone();
        widgets::round_button("camera-photo-symbolic", "Screenshot", move || ctx.show(PAGE)).upcast()
    });
    let sh = Rc::downgrade(shell);
    reg.find_page("Screenshot", "screen capture print snapshot", "camera-photo-symbolic", PAGE);
    reg.page(PAGE, true, move |ctx| Page { widget: page(&sh, ctx).upcast(), on_show: None, on_hide: None });
    reg.gallery_story("Screenshots", |i| i.show(PAGE));
}

/// Three round buttons, like the power menu.
fn page(shell: &Weak<Shell>, ctx: &Ctx) -> gtk::Box {
    let row = gtk::Box::builder().spacing(14).css_classes(["island-page", "panel"]).build();
    let shots: [(&str, &str, fn() -> Action); 3] = [
        ("selection-mode-symbolic", "Region", || Action::Screenshot { show_pointer: false, path: None }),
        ("video-display-symbolic", "Screen", || Action::ScreenshotScreen { write_to_disk: true, show_pointer: false, path: None }),
        ("focus-windows-symbolic", "Window", || Action::ScreenshotWindow { id: None, write_to_disk: true, show_pointer: false, path: None }),
    ];
    for (icon, label, action) in shots {
        let button = gtk::Button::builder().icon_name(icon).halign(gtk::Align::Center).css_classes(["circular", "screenshot-button"]).build();
        widgets::name(&button, label);
        let caption = gtk::Label::builder().label(label).css_classes(["caption"]).build();
        let item = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        item.append(&button);
        item.append(&caption);
        row.append(&item);

        let (ctx, sh) = (ctx.clone(), shell.clone());
        button.connect_clicked(move |_| {
            ctx.collapse();
            let Some(shell) = sh.upgrade() else { return };
            if nirikara_core::is_fake() {
                return eprintln!("screenshots: {label} screenshot (gallery: nothing taken)");
            }
            // After the island closed, so it is not in the picture.
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || shell.niri.action(action()));
        });
    }
    row
}
