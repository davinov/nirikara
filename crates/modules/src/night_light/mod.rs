//! Night Light: a quick settings tile that makes every screen warmer, like
//! GNOME's. It has one fixed temperature and no schedule.

mod gamma;

use gtk::prelude::*;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "night_light", title: "Night Light", icon: "night-light-symbolic", description: "A Night Light tile in quick settings. It makes the screens warmer.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if nirikara_core::is_fake() {
        let s = shell.clone();
        reg.gallery_story("Night light", move |i| {
            s.edit_config(|c| c.appearance.night_light = true);
            i.open_quick("main");
        });
    } else {
        match gamma::Gamma::start() {
            Ok(g) => {
                let g = Rc::new(g);
                let gs = g.clone();
                shell.config.subscribe(move |c| gs.set(c.appearance.night_light));
                nirikara_core::on_drop(move || g.stop());
            }
            // No tile when niri cannot set the gamma.
            Err(e) => return eprintln!("night light: {e}"),
        }
    }
    let s = shell.clone();
    reg.quick_tile(move |_| {
        let tile = Tile::new("night-light-symbolic", "Night Light", false);
        let sh = s.clone();
        tile.on_toggle(move |on| sh.edit_config(|c| c.appearance.night_light = on));
        let t = tile.clone();
        s.config.subscribe(move |c| t.set(c.appearance.night_light, ""));
        tile.root.upcast()
    });
}
