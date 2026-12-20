//! Privacy: an icon in the island, right after the clock, while an app uses
//! the microphone, a camera or a screen share. Its tooltip names the apps.
//! While an app uses the microphone, a call pill also shows at the start of
//! the island: a click focuses the app's window, and a button mutes the mic.

mod gallery;
mod service;
mod window;

pub use service::*;

use adw::prelude::*;
use nirikara_core::niri::NiriAction;
use nirikara_core::{Module, Registry, Shell, css};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "privacy", title: "Privacy", icon: "audio-input-microphone-symbolic", description: "An icon in the island while an app uses the microphone, a camera or a screen share, and a call pill to mute the microphone.", start, prefs: |_| {} };

type Pick = fn(&InUse) -> &Vec<String>;

const KINDS: [(&str, &str, Pick); 3] = [
    ("audio-input-microphone-symbolic", "Microphone", |u| &u.mic),
    ("camera-web-symbolic", "Camera", |u| &u.camera),
    ("video-display-symbolic", "Screen share", |u| &u.screen),
];

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("privacy/style.css"));
    let privacy = Privacy::new();
    if nirikara_core::is_fake() {
        gallery::add(&privacy, reg);
    }
    let p = privacy.clone();
    reg.island_item(move |ctx| call_pill(&p, ctx));
    // One zone for the three icons, hidden while nothing is in use.
    reg.status_zone(None, move |_| {
        let zone = gtk::Box::builder().spacing(8).build();
        for (icon, label, pick) in KINDS {
            let img = gtk::Image::builder().icon_name(icon).css_classes(["error"]).build();
            let i = img.clone();
            privacy.state.subscribe(move |u| {
                let apps = pick(u);
                i.set_visible(!apps.is_empty());
                let text = format!("{label}: {}", apps.join(", "));
                i.set_tooltip_text(Some(&text));
                nirikara_core::widgets::name(&i, &text);
            });
            zone.append(&img);
        }
        let z = zone.clone();
        privacy.state.subscribe(move |u| z.set_visible(u != &InUse::default()));
        zone.upcast()
    });
}

/// The call pill: the call and camera icons focus the app's window, the
/// microphone button mutes it.
fn call_pill(privacy: &Rc<Privacy>, ctx: &nirikara_core::module::Ctx) -> gtk::Widget {
    let icons = gtk::Box::builder().spacing(6).build();
    icons.append(&gtk::Image::builder().icon_name("call-start-symbolic").css_classes(["success"]).build());
    let camera = gtk::Image::from_icon_name("camera-web-symbolic");
    icons.append(&camera);
    let focus = gtk::Button::builder().child(&icons).focus_on_click(false).css_classes(["flat", "island-zone"]).build();
    let mute = gtk::Button::builder().focus_on_click(false).css_classes(["flat", "island-zone"]).build();
    let pill = gtk::Box::builder().css_classes(["call-pill"]).build();
    pill.append(&focus);
    pill.append(&mute);

    let (p, shell) = (privacy.clone(), ctx.shell.clone());
    focus.connect_clicked(move |_| {
        let Some(call) = p.call.get() else { return };
        if let Some(id) = window::find(&shell.niri.state.get().windows, &call) {
            shell.niri.action(NiriAction::FocusWindow { id });
        }
    });
    let p = privacy.clone();
    mute.connect_clicked(move |_| p.toggle_mute());

    let (pl, f) = (pill.clone(), focus.clone());
    privacy.call.subscribe(move |call| {
        pl.set_visible(call.is_some());
        let Some(call) = call else { return };
        camera.set_visible(call.camera);
        let text = format!("Call: {}", call.app);
        f.set_tooltip_text(Some(&text));
        nirikara_core::widgets::name(&f, &text);
    });
    privacy.muted.subscribe(move |muted| {
        let (icon, text) = match muted {
            true => ("microphone-sensitivity-muted-symbolic", "Unmute Microphone"),
            false => ("audio-input-microphone-symbolic", "Mute Microphone"),
        };
        mute.set_icon_name(icon);
        mute.set_tooltip_text(Some(text));
        nirikara_core::widgets::name(&mute, text);
        match muted {
            true => mute.add_css_class("error"),
            false => mute.remove_css_class("error"),
        }
    });
    pill.upcast()
}
