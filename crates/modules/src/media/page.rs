//! The media page, and the cover helper both views use.

use super::{Media, Player};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Covers bigger than this are dropped: a player must not make us read without end.
const COVER_MAX: usize = 8 << 20;

/// Players control the cover URL, so only local files and https are read.
fn cover_scheme_ok(art: &str) -> bool {
    art.starts_with("file://") || art.starts_with("https://")
}

/// Loads a cover URL (file:// or https://) into `image`. Without a cover, the image hides.
pub fn set_cover(image: &gtk::Image, art: &str) {
    image.set_visible(false);
    if !cover_scheme_ok(art) {
        return;
    }
    let (image, file) = (image.clone(), gio::File::for_uri(art));
    nirikara_core::spawn(async move {
        // Only regular files: not /dev/zero or a FIFO.
        if file.uri_scheme().as_deref() == Some("file") {
            let info = file.query_info_future("standard::type", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT);
            if !info.await.is_ok_and(|i| i.file_type() == gio::FileType::Regular) {
                return;
            }
        }
        // https covers go through gvfs. Read one byte more than the cap to see if it is too big.
        let Ok(stream) = file.read_future(glib::Priority::DEFAULT).await else { return };
        let Ok((mut bytes, n, None)) = stream.read_all_future(vec![0; COVER_MAX + 1], glib::Priority::DEFAULT).await
        else {
            return;
        };
        if n > COVER_MAX {
            return;
        }
        bytes.truncate(n);
        if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
            image.set_paintable(Some(&texture));
            image.set_visible(true);
        }
    });
}

fn time(us: i64) -> String {
    let s = us.max(0) / 1_000_000;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn page(media: &Rc<Media>) -> nirikara_core::module::Page {
    // Cover and text on top, then the progress, then the controls.
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .css_classes(["island-page", "panel", "media-page"])
        .width_request(360)
        .build();
    let top = gtk::Box::builder().spacing(14).build();
    let cover = gtk::Image::builder().pixel_size(84).css_classes(["cover"]).build();
    top.append(&cover);
    let right = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    top.append(&right);
    root.append(&top);

    // App name, with arrows when several players are there.
    let app = gtk::Box::builder().spacing(4).build();
    let prev_player = small_button("go-previous-symbolic", "Previous Player");
    let next_player = small_button("go-next-symbolic", "Next Player");
    let app_name = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).hexpand(true).build();
    app.append(&app_name);
    app.append(&prev_player);
    app.append(&next_player);
    right.append(&app);
    let title = gtk::Label::builder()
        .css_classes(["title-4"])
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .margin_top(2)
        .build();
    let artist =
        gtk::Label::builder().css_classes(["dim-label"]).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    right.append(&title);
    right.append(&artist);

    // The bar spans the page; the times sit under its two ends.
    let progress = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
    nirikara_core::widgets::name(&progress, "Position");
    let elapsed = gtk::Label::builder().css_classes(["caption", "dim-label", "numeric"]).build();
    let total =
        gtk::Label::builder().css_classes(["caption", "dim-label", "numeric"]).hexpand(true).xalign(1.0).build();
    let times = gtk::Box::builder().margin_start(10).margin_end(10).build();
    times.append(&elapsed);
    times.append(&total);
    let track = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    track.append(&progress);
    track.append(&times);
    root.append(&track);

    let controls = gtk::Box::builder().spacing(20).halign(gtk::Align::Center).build();
    let prev = gtk::Button::builder()
        .icon_name("media-skip-backward-symbolic")
        .tooltip_text("Previous")
        .css_classes(["flat", "circular", "skip"])
        .valign(gtk::Align::Center)
        .build();
    let play = gtk::Button::builder().css_classes(["circular", "suggested-action", "play"]).build();
    let next = gtk::Button::builder()
        .icon_name("media-skip-forward-symbolic")
        .tooltip_text("Next")
        .css_classes(["flat", "circular", "skip"])
        .valign(gtk::Align::Center)
        .build();
    nirikara_core::widgets::name(&prev, "Previous");
    nirikara_core::widgets::name(&next, "Next");
    controls.append(&prev);
    controls.append(&play);
    controls.append(&next);
    root.append(&controls);

    let m = media.clone();
    prev_player.connect_clicked(move |_| m.cycle(-1));
    let m = media.clone();
    next_player.connect_clicked(move |_| m.cycle(1));
    let m = media.clone();
    prev.connect_clicked(move |_| m.previous());
    let m = media.clone();
    play.connect_clicked(move |_| m.play_pause());
    let m = media.clone();
    next.connect_clicked(move |_| m.next());
    let m = media.clone();
    progress.connect_change_value(move |_, _, v| {
        m.seek(v as i64);
        glib::Propagation::Proceed
    });

    // The cover only reloads when the URL changes.
    let last_art = RefCell::new(None::<String>);
    let m = media.clone();
    let p = progress.clone();
    let show = move |_: &Vec<Player>| {
        let players = m.players.get();
        let Some(player) = m.shown() else { return };
        app_name.set_label(&player.identity);
        prev_player.set_visible(players.len() > 1);
        next_player.set_visible(players.len() > 1);
        // Without a title, the title shows the app name: no need to say it twice.
        app.set_visible(!player.title.is_empty() || players.len() > 1);
        title.set_label(if player.title.is_empty() { &player.identity } else { &player.title });
        artist.set_label(&player.artist);
        artist.set_visible(!player.artist.is_empty());
        nirikara_core::widgets::name(&play, if player.playing { "Pause" } else { "Play" });
        play.set_icon_name(if player.playing {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        });
        prev.set_sensitive(player.can_prev);
        next.set_sensitive(player.can_next);
        p.set_visible(player.length > 0);
        times.set_visible(player.length > 0);
        p.set_sensitive(player.can_seek);
        p.set_range(0.0, player.length.max(1) as f64);
        total.set_label(&time(player.length));
        let key = format!("{}|{}", player.bus, player.art);
        if last_art.borrow().as_ref() != Some(&key) {
            set_cover(&cover, &player.art);
            last_art.replace(Some(key));
        }
    };
    media.players.subscribe(show.clone());
    let s = show.clone();
    let m = media.clone();
    media.current.subscribe(move |_| s(&m.players.get()));
    media.position.subscribe(move |pos| {
        progress.set_value(*pos as f64);
        elapsed.set_label(&time(*pos));
    });

    // Position is not sent on changes: read it each second while the page is open.
    let m = media.clone();
    let ticking = Rc::new(Cell::new(false));
    let r = root.clone();
    let on_show = move || {
        m.refresh_position();
        if !ticking.replace(true) {
            let (m, r, t) = (m.clone(), r.clone(), ticking.clone());
            glib::timeout_add_seconds_local(1, move || {
                if !r.is_mapped() {
                    t.set(false);
                    return glib::ControlFlow::Break;
                }
                m.refresh_position();
                glib::ControlFlow::Continue
            });
        }
    };
    nirikara_core::module::Page { widget: root.upcast(), on_show: Some(Box::new(on_show)), on_hide: None }
}

fn small_button(icon: &str, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["flat", "circular"]).build();
    nirikara_core::widgets::name(&b, tooltip);
    b
}

#[cfg(test)]
mod tests {
    use super::cover_scheme_ok;

    #[test]
    fn only_files_and_https_covers() {
        assert!(cover_scheme_ok("file:///home/me/cover.jpg"));
        assert!(cover_scheme_ok("https://i.scdn.co/image/abc"));
        assert!(!cover_scheme_ok(""));
        assert!(!cover_scheme_ok("http://example.com/a.png"));
        assert!(!cover_scheme_ok("smb://server/share/a.png"));
        assert!(!cover_scheme_ok("sftp://host/a.png"));
        assert!(!cover_scheme_ok("/dev/zero"));
    }
}
