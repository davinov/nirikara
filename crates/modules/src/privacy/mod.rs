//! Privacy: an icon in the island, right after the clock, while an app uses
//! the microphone, a camera or a screen share. Its tooltip names the apps.

mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "privacy", title: "Privacy", icon: "audio-input-microphone-symbolic", description: "An icon in the island while an app uses the microphone, a camera or a screen share.", start, prefs: |_| {} };

type Pick = fn(&InUse) -> &Vec<String>;

const KINDS: [(&str, &str, Pick); 3] = [
    ("audio-input-microphone-symbolic", "Microphone", |u| &u.mic),
    ("camera-web-symbolic", "Camera", |u| &u.camera),
    ("video-display-symbolic", "Screen share", |u| &u.screen),
];

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let privacy = Privacy::new();
    if nirikara_core::is_fake() {
        gallery(&privacy, reg);
    }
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

/// Gallery: a privacy section, one switch per kind.
fn gallery(privacy: &Rc<Privacy>, reg: &mut Registry) {
    let row = section("Privacy");
    let switches: Vec<adw::SwitchRow> = KINDS.iter().map(|(_, label, _)| switch_row(label, *label == "Microphone")).collect();
    switches.iter().for_each(|s| row.add_row(s));
    let (r, st) = (row.clone(), privacy.state.clone());
    let s = switches.clone();
    let apply: Apply = Rc::new(move || {
        let on = |i: usize, app: &str| if r.enables_expansion() && s[i].is_active() { vec![app.to_string()] } else { vec![] };
        st.update(InUse { mic: on(0, "Firefox"), camera: on(1, "Zoom"), screen: on(2, "OBS Studio") });
    });
    on_enable(&row, &apply);
    switches.iter().for_each(|s| on_switch(s, &apply));
    apply();
    reg.gallery_row("hardware", "", &row);
}
