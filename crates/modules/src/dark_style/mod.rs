//! Dark style: a tile for GNOME's color scheme. The service is in core,
//! because the settings app and the gallery use it too.

use gtk::prelude::*;
use nirikara_core::widgets::tile::Tile;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "dark_style", title: "Dark Style", icon: "weather-clear-night-symbolic", description: "A Dark Style tile in quick settings. The style itself is in Appearance.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let appearance = shell.appearance.clone();
    let (a, b) = (appearance.clone(), appearance.clone());
    reg.find_toggle("Dark Style", "dark mode theme appearance", "weather-clear-night-symbolic", move || Some(a.dark.get()), move |on| b.set_dark(on));
    reg.quick_tile(move |_| {
        let tile = Tile::new("weather-clear-night-symbolic", "Dark Style", false);
        let a = appearance.clone();
        tile.on_toggle(move |on| a.set_dark(on));
        let t = tile.clone();
        appearance.dark.subscribe(move |on| t.set(*on, ""));
        tile.root.upcast()
    });
}
