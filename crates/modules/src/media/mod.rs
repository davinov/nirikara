//! Media controls (MPRIS): while a player has something loaded, a small cover
//! and bars show at the start of the island. The bars follow the bass, mids
//! and highs of the sound. A click opens the media page.

mod gallery;
mod page;
mod service;

pub use page::set_cover;
pub use service::*;

use adw::prelude::*;
use nirikara_core::{Module, Registry, Shell, css};
use std::cell::RefCell;
use std::rc::Rc;

pub const MODULE: Module = Module { id: "media", title: "Media Controls", icon: "multimedia-player-symbolic", description: "While music or a video plays: its cover in the island, and a page with the controls.", start, prefs: |_| {} };

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("media/style.css"));
    let media = Media::new();
    if nirikara_core::is_fake() {
        gallery::add(&media, reg);
    }
    // The bars want the levels only while something plays.
    let levels = crate::sound::levels::shared();
    let (m, l) = (media.clone(), levels.clone());
    let follow = Rc::new(move || l.want("media", m.shown().is_some_and(|p| p.playing)));
    let l = levels.clone();
    nirikara_core::on_drop(move || l.want("media", false));
    let f = follow.clone();
    media.players.subscribe(move |_| f());
    media.current.subscribe(move |_| follow());

    let m = media.clone();
    reg.action("media-play-pause", move || m.play_pause());
    let m = media.clone();
    reg.action("media-next", move || m.next());
    let m = media.clone();
    reg.action("media-previous", move || m.previous());

    let m = media.clone();
    reg.island_item(move |ctx| {
        let cover = gtk::Image::builder().pixel_size(18).css_classes(["cover"]).build();
        let bars = bars(&levels);
        let item = gtk::Box::builder().spacing(6).css_classes(["media-item"]).tooltip_text("Media").build();
        item.append(&cover);
        item.append(&bars);
        let zone = nirikara_core::island::zone(&item, ctx.island.clone(), "media");
        nirikara_core::widgets::name(&zone, "Media");

        let (m2, last_art) = (m.clone(), RefCell::new(None::<String>));
        let i = item.clone();
        let show = move || {
            let player = m2.shown();
            i.set_visible(player.is_some());
            let Some(p) = player else { return };
            let key = format!("{}|{}", p.bus, p.art);
            if last_art.borrow().as_ref() != Some(&key) {
                page::set_cover(&cover, &p.art);
                last_art.replace(Some(key));
            }
        };
        let s = Rc::new(show);
        let s2 = s.clone();
        m.players.subscribe(move |_| s2());
        m.current.subscribe(move |_| s());
        zone.upcast()
    });

    reg.page("media", true, move |_| page::page(&media));
}

/// Three bars, redrawn on each new level: bass, mids, highs.
fn bars(levels: &Rc<crate::sound::levels::Levels>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(10).content_height(14).valign(gtk::Align::Center).build();
    let bands = levels.bands.clone();
    area.set_draw_func(move |area, cr, _, h| {
        let color = area.color();
        cr.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), 0.85);
        for (i, level) in bands.get().iter().enumerate() {
            // A short bar even in silence, so the item keeps its shape.
            let bar = (h as f64) * (0.2 + 0.8 * *level as f64);
            let x = i as f64 * 4.0;
            let y = (h as f64 - bar) / 2.0;
            let r = 1.0;
            cr.new_sub_path();
            cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
            cr.arc(x + 2.0 - r, y + r, r, 1.5 * std::f64::consts::PI, 0.0);
            cr.arc(x + 2.0 - r, y + bar - r, r, 0.0, 0.5 * std::f64::consts::PI);
            cr.arc(x + r, y + bar - r, r, 0.5 * std::f64::consts::PI, std::f64::consts::PI);
            cr.close_path();
        }
        let _ = cr.fill();
    });
    let a = area.clone();
    levels.bands.subscribe(move |_| a.queue_draw());
    area
}
