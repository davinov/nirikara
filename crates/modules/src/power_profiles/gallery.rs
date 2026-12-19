//! Gallery: a power profiles section, and the Power mode story.

use super::{PAGE, PROFILES, PowerProfiles};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{bind, section};
use std::rc::Rc;

pub fn add(pp: &Rc<PowerProfiles>, reg: &mut Registry) {
    pp.active.set(Some("balanced".into()));
    let p = pp.clone();
    reg.gallery_story("Power mode", move |i| {
        p.active.update(Some("power-saver".into()));
        i.open_quick(PAGE);
    });
    let row = section("Power Profiles");
    let profile = adw::ComboRow::builder().title("Profile").model(&gtk::StringList::new(&PROFILES)).selected(1).build();
    row.add_row(&profile);
    let (p, w) = (profile.clone(), profile.clone());
    // The Power Mode tile and page change the profile.
    let write = move |v: &String| {
        if let Some(i) = PROFILES.iter().position(|p| p == v) {
            w.set_selected(i as u32);
        }
    };
    let apply = bind(&row, &pp.active, move || PROFILES[p.selected() as usize].to_string(), write);
    profile.connect_selected_notify(move |_| apply());
    reg.gallery_row("hardware", "", &row);
}
