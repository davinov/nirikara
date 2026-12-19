//! Gallery: a privacy section, one switch per kind.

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
}
