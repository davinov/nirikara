//! Gallery: a media section, and the media page story.

use super::{Media, Player};
use adw::prelude::*;
use nirikara_core::Registry;
use nirikara_core::knobs::{Apply, on_enable, on_switch, section, switch_row};
use std::rc::Rc;

pub fn add(media: &Rc<Media>, reg: &mut Registry) {
    let row = section("Media");
    let playing = switch_row("Playing", true);
    let cover = switch_row("Cover", true);
    let two = switch_row("Second Player", false);
    row.add_row(&playing);
    row.add_row(&cover);
    row.add_row(&two);
    let (r, p, c, t, m) = (row.clone(), playing.clone(), cover.clone(), two.clone(), media.clone());
    let apply: Apply = Rc::new(move || {
        let mut players = Vec::new();
        if r.enables_expansion() {
            players.push(Player {
                bus: "org.mpris.MediaPlayer2.spotify".into(),
                identity: "Spotify".into(),
                art: if c.is_active() { sample_cover() } else { String::new() },
                title: "Northern Lights".into(),
                artist: "Aurora Quartet".into(),
                length: 214_000_000,
                playing: p.is_active(),
                loaded: true,
                can_next: true,
                can_prev: true,
                can_seek: true,
                ..Default::default()
            });
            if t.is_active() {
                players.push(Player {
                    bus: "org.mpris.MediaPlayer2.firefox.instance_1".into(),
                    identity: "Mozilla Firefox".into(),
                    title: "Building a GTK shell — talk".into(),
                    length: 2_700_000_000,
                    loaded: true,
                    can_seek: true,
                    ..Default::default()
                });
            }
        }
        m.players.update(Vec::new());
        players.into_iter().for_each(|pl| m.set(pl));
        m.position.set(72_000_000);
    });
    on_enable(&row, &apply);
    on_switch(&playing, &apply);
    on_switch(&cover, &apply);
    on_switch(&two, &apply);
    apply();
    // The page's play button changes the sample too.
    let m = media.clone();
    media.players.subscribe(move |_| {
        if let Some(pl) = m.shown().filter(|pl| pl.bus.ends_with("spotify")) {
            playing.set_active(pl.playing);
        }
    });
    reg.gallery_row("hardware", "", &row);
    reg.gallery_story("Media", |i| i.show("media"));
}

/// Gallery: a small gradient cover, saved once to a temporary file.
fn sample_cover() -> String {
    let path = gtk::glib::tmp_dir().join("nirikara-gallery-cover.png");
    if !path.exists() {
        let size = 64;
        let pixels: Vec<u8> = (0..size * size)
            .flat_map(|i| {
                let (x, y) = (i % size, i / size);
                [(80 + x * 2) as u8, (40 + y) as u8, (160 + y) as u8]
            })
            .collect();
        let bytes = gtk::glib::Bytes::from_owned(pixels);
        let texture =
            gtk::gdk::MemoryTexture::new(size as i32, size as i32, gtk::gdk::MemoryFormat::R8g8b8, &bytes, size * 3);
        if texture.save_to_png(&path).is_err() {
            return String::new();
        }
    }
    gtk::gio::File::for_path(path).uri().into()
}
