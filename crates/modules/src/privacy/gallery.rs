//! Gallery: a privacy section, one switch per kind, and the call pill stories.

use super::{Call, InUse, KINDS, Privacy};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use std::rc::Rc;

pub fn add(privacy: &Rc<Privacy>, reg: &mut Registry) {
    let row = section("Privacy");
    let switches: Vec<adw::SwitchRow> = KINDS.iter().map(|(_, label, _)| switch_row(label, *label == "Microphone")).collect();
    switches.iter().for_each(|s| row.add_row(s));
    let muted = switch_row("Muted", false);
    row.add_row(&muted);
    let (r, p, m) = (row.clone(), privacy.clone(), muted.clone());
    let s = switches.clone();
    let apply: Apply = Rc::new(move || {
        let on = |i: usize, app: &str| if r.enables_expansion() && s[i].is_active() { vec![app.to_string()] } else { vec![] };
        set(&p, InUse { mic: on(0, "Zoom"), camera: on(1, "Zoom"), screen: on(2, "OBS Studio") });
        p.muted.update(m.is_active());
    });
    on_enable(&row, &apply);
    switches.iter().for_each(|s| on_switch(s, &apply));
    on_switch(&muted, &apply);
    apply();
    // The pill's mute button changes the sample too.
    privacy.muted.subscribe(move |m| muted.set_active(*m));
    reg.gallery_row("hardware", "", &row);

    for (title, camera, mute) in [("Island: call", false, false), ("Island: video call", true, false), ("Island: muted call", true, true)] {
        let (s, p) = (switches.clone(), privacy.clone());
        reg.gallery_story(title, move |_| {
            s[0].set_active(true);
            s[1].set_active(camera);
            s[2].set_active(false);
            p.muted.update(mute);
        });
    }
}

/// Sets the apps in use, and the call: the first app on the microphone.
fn set(privacy: &Privacy, used: InUse) {
    let call = used.mic.first().map(|app| Call {
        app: app.clone(),
        binary: Some(app.to_lowercase()),
        camera: used.camera.contains(app),
        ..Default::default()
    });
    privacy.state.update(used);
    privacy.call.update(call);
}
