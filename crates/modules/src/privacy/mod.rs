//! Privacy: an icon in the island, right after the clock, while an app uses
//! the microphone, a camera, a screen share or the location. Its tooltip names
//! the apps, except for the location: geoclue does not tell which app uses it.

mod gallery;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "privacy", title: "Privacy", icon: "audio-input-microphone-symbolic", description: "An icon in the island while an app uses the microphone, a camera, a screen share or the location.", start, prefs: |_| {} };

type Pick = fn(&InUse) -> &Vec<String>;

const KINDS: [(&str, &str, Pick); 3] = [
    ("audio-input-microphone-symbolic", "Microphone", |u| &u.mic),
    ("camera-web-symbolic", "Camera", |u| &u.camera),
    ("video-display-symbolic", "Screen share", |u| &u.screen),
];

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let privacy = Privacy::new();
    if nirikara_core::is_fake() {
        gallery::add(&privacy, reg);
    }
    // One zone for the four icons, hidden while nothing is in use.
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
        let img = gtk::Image::builder().icon_name("location-services-active-symbolic").css_classes(["error"]).build();
        img.set_tooltip_text(Some("Location"));
        nirikara_core::widgets::name(&img, "Location");
        let i = img.clone();
        privacy.state.subscribe(move |u| i.set_visible(u.location));
        zone.append(&img);
        let z = zone.clone();
        privacy.state.subscribe(move |u| z.set_visible(u != &InUse::default()));
        zone.upcast()
    });
}
