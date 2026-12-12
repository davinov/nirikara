//! Gallery: a sound section, and the volume OSD story.

use super::{Audio, AudioState};
use adw::prelude::*;
use niri_shell_core::Registry;
use niri_shell_core::knobs::{Apply, on_enable, on_spin, on_switch, section, spin_row, switch_row};
use std::rc::Rc;

pub fn gallery(audio: &Rc<Audio>, reg: &mut Registry) {
    audio.state.set(Some(AudioState { volume: 0.6, muted: false }));
    let row = section("Sound");
    let volume = spin_row("Volume", 1.0, 0.05, 0.6);
    let muted = switch_row("Muted", false);
    row.add_row(&volume);
    row.add_row(&muted);
    let (r, v, m, st) = (row.clone(), volume.clone(), muted.clone(), audio.state.clone());
    // Like on the real shell, a change shows the volume OSD.
    let apply: Apply = Rc::new(move || {
        st.update(r.enables_expansion().then(|| AudioState { volume: v.value(), muted: m.is_active() }));
    });
    on_enable(&row, &apply);
    on_spin(&volume, &apply);
    on_switch(&muted, &apply);
    audio.state.subscribe(move |a| {
        if let Some(a) = a {
            volume.set_value(a.volume);
            muted.set_active(a.muted);
        }
    });
    reg.gallery_row("hardware", "", &row);
    reg.gallery_story("Island: volume OSD", |i| i.flash_osd("audio-volume-medium-symbolic", 0.6));
}
