//! Power profiles (power-profiles-daemon): a tile that cycles them, and a
//! page to pick one.

mod gallery;
mod page;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "power_profiles", title: "Power Profiles", icon: "power-profile-balanced-symbolic", description: "A tile in quick settings to switch between power saver, balanced and performance.", start, prefs: |_| {} };

const PAGE: &str = "power-profiles";

/// The click order on the tile. Power saver is one click from balanced. It
/// never goes from performance straight to power saver: on firmware with no
/// low-power profile, the daemon then falls back to balanced.
const CYCLE: [&str; 3] = ["balanced", "power-saver", "performance"];

pub(crate) fn label(profile: &str) -> &'static str {
    match profile {
        "power-saver" => "Power Saver",
        "performance" => "Performance",
        _ => "Balanced",
    }
}

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    let pp = PowerProfiles::new();
    if nirikara_core::is_fake() {
        gallery::add(&pp, reg);
    }

    let p = pp.clone();
    reg.quick_tile(move |ctx| {
        let tile = Tile::new("power-profile-balanced-symbolic", "Power Mode", true);
        let pp = p.clone();
        tile.on_toggle(move |_| {
            let current = pp.active.get().unwrap_or_default();
            let i = CYCLE.iter().position(|p| *p == current).unwrap_or(0);
            pp.set(CYCLE[(i + 1) % CYCLE.len()]);
        });
        tile.on_arrow(ctx.quick_page_opener(PAGE));
        let t = tile.clone();
        p.active.subscribe(move |p| {
            t.root.set_visible(p.is_some());
            let p = p.clone().unwrap_or_default();
            t.set_icon(&format!("power-profile-{p}-symbolic"));
            t.set(p != "balanced", label(&p));
        });
        tile.root.upcast()
    });

    let p = pp.clone();
    reg.find(
        "Power Mode",
        "power profile saver balanced performance battery",
        "power-profile-balanced-symbolic",
        move || p.active.get().map(|p| label(&p).to_string()),
        |ctx| ctx.quick_page_opener(PAGE)(),
    );
    reg.quick_page(PAGE, move |ctx| page::page(&pp, ctx.quick_page_opener("main")).upcast());
}
