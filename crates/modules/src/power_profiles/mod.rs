//! Power profiles (power-profiles-daemon): a tile that cycles them.

mod service;

pub use service::*;

use adw::prelude::*;
use niri_shell_core::knobs::{Apply, on_enable, section};
use niri_shell_core::widgets::tile::Tile;
use niri_shell_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "power_profiles", title: "Power Profiles", icon: "power-profile-balanced-symbolic", description: "A tile in quick settings to switch between power saver, balanced and performance.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let pp = PowerProfiles::new();
    if niri_shell_core::is_fake() {
        gallery(&pp, reg);
    }

    reg.quick_tile(move |_| {
        let tile = Tile::new("power-profile-balanced-symbolic", "Power Mode", false);
        let p = pp.clone();
        tile.on_toggle(move |_| {
            // Click cycles through the profiles.
            let current = p.active.get().unwrap_or_default();
            let i = PROFILES.iter().position(|p| *p == current).unwrap_or(0);
            p.set(PROFILES[(i + 1) % PROFILES.len()]);
        });
        let t = tile.clone();
        pp.active.subscribe(move |p| {
            t.root.set_visible(p.is_some());
            let p = p.clone().unwrap_or_default();
            t.set_icon(&format!("power-profile-{p}-symbolic"));
            let label = match p.as_str() {
                "power-saver" => "Power Saver",
                "performance" => "Performance",
                _ => "Balanced",
            };
            t.set(p != "balanced", label);
        });
        tile.root.upcast()
    });
}

/// Gallery: a power profiles section.
fn gallery(pp: &Rc<PowerProfiles>, reg: &mut Registry) {
    pp.active.set(Some("balanced".into()));
    let row = section("Power Profiles");
    let profile = adw::ComboRow::builder().title("Profile").model(&gtk::StringList::new(&PROFILES)).selected(1).build();
    row.add_row(&profile);
    let (r, p, st) = (row.clone(), profile.clone(), pp.active.clone());
    let apply: Apply =
        Rc::new(move || st.update(r.enables_expansion().then(|| PROFILES[p.selected() as usize].to_string())));
    on_enable(&row, &apply);
    let a = apply.clone();
    profile.connect_selected_notify(move |_| a());
    // The Power Mode tile cycles the profiles.
    pp.active.subscribe(move |v| {
        if let Some(i) = v.as_deref().and_then(|v| PROFILES.iter().position(|p| *p == v)) {
            profile.set_selected(i as u32);
        }
    });
    reg.gallery_row("hardware", "", &row);
}
