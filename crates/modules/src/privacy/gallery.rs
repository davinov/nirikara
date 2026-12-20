//! Gallery: a privacy section, one switch per kind, and screen share stories.

use super::{InUse, KINDS, Privacy};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use std::rc::Rc;

pub fn add(privacy: &Rc<Privacy>, reg: &mut Registry) {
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

    let st = privacy.state.clone();
    reg.gallery_story("Island: notifications during a screen share", move |_| {
        st.update(InUse { screen: vec!["OBS Studio".into()], ..Default::default() });
        post_some();
    });
    let st = privacy.state.clone();
    reg.gallery_story("Island: notifications after a screen share", move |_| {
        st.update(InUse { screen: vec!["OBS Studio".into()], ..Default::default() });
        post_some();
        st.update(InUse::default());
    });
}

/// Three messages from two apps, as if they came during a call.
fn post_some() {
    let Some(notes) = crate::notifications::current() else { return };
    for (app, title, body) in
        [("Chat", "Dana", "Are you free tonight?"), ("Mail", "Bank", "Your statement is ready"), ("Chat", "Dana", "Call me")]
    {
        notes.post(app, "mail-unread-symbolic", title, body, &[], |_| {});
    }
}
