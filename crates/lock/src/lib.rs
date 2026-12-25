//! The lock screen's view: the blurred wallpaper, the clock, the date and a
//! password field. The lock binary shows it on every screen; the gallery shows it too.

use gtk::prelude::*;
use gtk::{gdk, glib};
use nirikara_core::auth::Conversation;
use nirikara_modules::background::Background;
use nirikara_modules::battery::Battery;
use nirikara_modules::media::{Media, set_cover};
use nirikara_modules::notifications::lock_screen::Item;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub mod auth;
pub mod shots;

/// Length of the lock and unlock animations, in ms. Matches style.css.
const ANIMATION_MS: u64 = 400;

/// Without a key or a click for this long, the view goes back to the glance.
const IDLE: Duration = Duration::from_secs(10);

pub struct View {
    pub root: gtk::Widget,
    pub entry: gtk::PasswordEntry,
    /// The field, a breathing field while PAM checks, or nothing while PAM only talks.
    field: gtk::Stack,
    status: gtk::Label,
    /// The notifications, as the shell allows them (see `set_notifications`).
    notes: gtk::Box,
    /// The last PAM error: a new one shakes the field.
    error: RefCell<String>,
    /// The last key or click.
    last_input: Cell<Instant>,
}

/// At most this many notifications show; a line counts the rest.
const MAX_NOTES: usize = 3;

thread_local! {
    /// One of each for every screen's view.
    static SERVICES: (Rc<Media>, Rc<Battery>) = (Media::new(), Battery::new());
}

impl View {
    /// `shot` is the screen as it was before locking. The view starts as that
    /// screen, then [`View::show`] blurs it into the lock screen.
    pub fn new(background: &Background, shot: Option<&gdk::Texture>) -> Rc<Self> {
        load_css();
        let wallpaper = background.widget();
        wallpaper.add_css_class("lock-wallpaper");
        watch_accent(background);

        // Top: the date above the clock, then the notifications.
        let date = gtk::Label::builder().css_classes(["lock-date"]).build();
        let time = gtk::Label::builder().css_classes(["lock-clock"]).build();
        let header = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["lock-header"]).build();
        header.append(&date);
        header.append(&time);
        let notes = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(24)
            .halign(gtk::Align::Center)
            .visible(false)
            .css_classes(["lock-notes"])
            .build();

        // Middle: who is locked, and the field. Shown only once awake.
        let unlock = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .halign(gtk::Align::Center)
            .margin_bottom(32)
            .css_classes(["lock-unlock"])
            .build();
        let name = user_name();
        let avatar = adw::Avatar::new(88, Some(&name), true);
        if let Some(face) = face() {
            avatar.set_custom_image(Some(&face));
        }
        unlock.append(&avatar);
        unlock.append(&gtk::Label::builder().label(&name).css_classes(["lock-name"]).build());
        // GtkPasswordEntry shows a Caps Lock warning on its own.
        let entry = gtk::PasswordEntry::builder()
            .placeholder_text("Password")
            .width_request(280)
            .halign(gtk::Align::Center)
            .css_classes(["glass", "lock-entry"])
            .build();
        let busy = gtk::Box::builder().width_request(280).halign(gtk::Align::Center).css_classes(["glass", "lock-entry", "busy"]).build();
        let field = gtk::Stack::builder()
            .margin_top(12)
            .transition_type(gtk::StackTransitionType::Crossfade)
            .css_classes(["lock-field"])
            .build();
        field.add_named(&entry, Some("entry"));
        field.add_named(&busy, Some("busy"));
        field.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("none"));
        unlock.append(&field);
        let status = gtk::Label::builder().css_classes(["lock-status"]).justify(gtk::Justification::Center).build();
        unlock.append(&status);

        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["lock-column"]).build();
        let (media, battery) = SERVICES.with(|s| s.clone());
        column.append(&battery_row(&battery));
        let top = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Center).margin_top(32).build();
        top.append(&header);
        top.append(&notes);
        column.append(&top);
        column.append(&gtk::Box::builder().vexpand(true).build());
        column.append(&unlock);
        column.append(&media_card(&media));

        // Black under everything: without a screenshot, the lock fades in from black.
        let root = gtk::Overlay::builder().css_classes(["lock"]).build();
        // The blur and the scale spill over the edges: clip them.
        root.set_overflow(gtk::Overflow::Hidden);
        if let Some(shot) = shot {
            let picture = gtk::Picture::builder()
                .paintable(shot)
                .content_fit(gtk::ContentFit::Cover)
                .css_classes(["lock-shot"])
                .build();
            root.set_child(Some(&picture));
        }
        root.add_overlay(&wallpaper);
        root.add_overlay(&column);
        // Over everything: the fade to black before the screens turn off.
        root.add_overlay(&gtk::Box::builder().can_target(false).css_classes(["lock-black"]).build());

        let view = Rc::new(Self {
            root: root.upcast(),
            entry,
            field,
            status,
            notes,
            error: RefCell::default(),
            last_input: Cell::new(Instant::now()),
        });

        // Any key or click wakes the view. The field keeps the focus, so the
        // first key already types the password. Escape clears it, then rests.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let v = Rc::downgrade(&view);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(v) = v.upgrade() else { return glib::Propagation::Proceed };
            // The shell also asks for it, but it may be gone.
            v.fade_to_black(false);
            if key != gdk::Key::Escape {
                v.wake();
                return glib::Propagation::Proceed;
            }
            if v.entry.text().is_empty() {
                v.root.remove_css_class("awake");
            } else {
                v.entry.set_text("");
                v.wake();
            }
            glib::Propagation::Stop
        });
        view.root.add_controller(keys);
        let click = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        let v = Rc::downgrade(&view);
        click.connect_pressed(move |_, _, _, _| {
            if let Some(v) = v.upgrade() {
                v.fade_to_black(false);
                v.wake();
                v.entry.grab_focus();
            }
        });
        view.root.add_controller(click);

        // Each second: the clock, and back to the glance once idle with an empty field.
        let v = Rc::downgrade(&view);
        let tick = move || {
            let Some(v) = v.upgrade() else { return glib::ControlFlow::Break };
            if let Ok(now) = glib::DateTime::now_local() {
                time.set_label(&now.format("%H:%M").unwrap_or_default());
                date.set_label(&now.format("%A %e %B").unwrap_or_default().to_uppercase());
            }
            let idle = v.last_input.get().elapsed() > IDLE;
            if idle && v.entry.text().is_empty() && v.field.visible_child_name().as_deref() == Some("entry") {
                v.root.remove_css_class("awake");
            }
            glib::ControlFlow::Continue
        };
        tick();
        glib::timeout_add_seconds_local(1, tick);

        view
    }

    /// Shows the avatar and the field, until [`IDLE`] passes without input.
    fn wake(&self) {
        self.last_input.set(Instant::now());
        self.root.add_css_class("awake");
    }

    /// Shows `count` notifications, and `items` (who sent them, and their text
    /// when the shell sends it). Nothing when `count` is 0.
    pub fn set_notifications(&self, count: u32, items: &[Item]) {
        while let Some(child) = self.notes.first_child() {
            self.notes.remove(&child);
        }
        self.notes.set_visible(count > 0);
        let n = count as usize;
        let line = |text: String| gtk::Label::builder().label(text).css_classes(["lock-notes-count"]).build();
        if items.is_empty() {
            self.notes.append(&line(if n == 1 { "1 notification".into() } else { format!("{n} notifications") }));
            return;
        }
        // Apps only: one row per app, with its count.
        let mut rows: Vec<(Item, usize)> = Vec::new();
        for item in items {
            match rows.iter_mut().find(|(r, _)| item.2.is_empty() && r.2.is_empty() && r.1 == item.1) {
                Some((_, count)) => *count += 1,
                None => rows.push((item.clone(), 1)),
            }
        }
        let shown: usize = rows.iter().take(MAX_NOTES).map(|r| r.1).sum();
        for ((icon, app, title, body), count) in rows.iter().take(MAX_NOTES) {
            let row = gtk::Box::builder().spacing(12).css_classes(["glass", "lock-note"]).build();
            let image = gtk::Image::builder().pixel_size(24).valign(gtk::Align::Start).build();
            match gtk::gio::Icon::for_string(icon) {
                Ok(i) if !icon.is_empty() => image.set_from_gicon(&i),
                _ => image.set_icon_name(Some("preferences-system-notifications-symbolic")),
            }
            row.append(&image);
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
            let label = |s: &str, class: &str, lines: i32| {
                gtk::Label::builder()
                    .label(s)
                    .xalign(0.0)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .lines(lines)
                    .max_width_chars(40)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes([class])
                    .build()
            };
            // Apps only: the app's name. Full: the title, then the body.
            let heading = if title.is_empty() { app } else { title };
            text.append(&label(heading, "lock-note-title", 1));
            if !body.is_empty() {
                text.append(&label(body, "lock-note-body", 2));
            }
            row.append(&text);
            if *count > 1 {
                row.append(&gtk::Label::builder().label(count.to_string()).css_classes(["lock-note-count"]).build());
            }
            self.notes.append(&row);
        }
        if n > shown {
            let more = n - shown;
            self.notes.append(&line(if more == 1 { "1 more notification".into() } else { format!("{more} more notifications") }));
        }
    }

    /// Calls `f` with the typed answer when Enter is pressed. The field is cleared.
    pub fn connect_submit(&self, f: impl Fn(String) + 'static) {
        self.entry.connect_activate(move |e| {
            let answer = e.text().to_string();
            if answer.is_empty() {
                return;
            }
            e.set_text("");
            f(answer);
        });
    }

    /// Shows PAM's conversation: its question in the field, its messages below.
    /// shortcut: a question whose answer may show (a user name) is still hidden; no PAM setup asks one at unlock.
    /// `side`: the message of the conversation running beside it (the fingerprint).
    pub fn set(&self, conv: &Conversation, side: &str) {
        let lines: Vec<&str> = [conv.error.as_str(), conv.info.as_str(), side].into_iter().filter(|s| !s.is_empty()).collect();
        self.status.set_label(&lines.join("\n"));
        if !conv.error.is_empty() && *self.error.borrow() != conv.error {
            self.wake();
            self.field.add_css_class("shake");
            let field = self.field.clone();
            glib::timeout_add_local_once(Duration::from_millis(ANIMATION_MS), move || field.remove_css_class("shake"));
        }
        self.error.replace(conv.error.clone());
        let page = match (&conv.prompt, conv.busy) {
            (Some(_), _) => "entry",
            (None, true) => "busy",
            (None, false) => "none",
        };
        self.field.set_visible_child_name(page);
        self.entry.set_placeholder_text(conv.label().or(Some("Password")));
        if page == "entry" {
            self.entry.grab_focus();
        }
    }

    /// Fades to black before the screens turn off, or back when they wake.
    /// Wakes to the glance.
    pub fn fade_to_black(&self, black: bool) {
        if black {
            self.root.remove_css_class("awake");
            self.root.add_css_class("black");
        } else {
            self.root.remove_css_class("black");
        }
    }

    /// Blurs the screen into the lock screen. Call it once the view is shown.
    pub fn show(&self) {
        // Waits a frame, so the start state is drawn and CSS can animate from it.
        let root = self.root.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || root.add_css_class("shown"));
    }

    /// Plays the lock animation backwards, then calls `done`.
    pub fn hide(&self, done: impl FnOnce() + 'static) {
        self.root.remove_css_class("shown");
        glib::timeout_add_local_once(std::time::Duration::from_millis(ANIMATION_MS), done);
    }
}

fn load_css() {
    thread_local!(static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if DONE.replace(true) {
        return;
    }
    let css = gtk::CssProvider::new();
    css.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("a display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// Tints the caret and the focus ring with the wallpaper's color. Keeps white
/// for a plain color or the generative background.
fn watch_accent(background: &Background) {
    thread_local!(static CSS: gtk::CssProvider = {
        let css = gtk::CssProvider::new();
        // Above style.css, which sets the white default.
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        css
    });
    background.look.subscribe(|look| {
        let color = look.texture.as_ref().and_then(|t| {
            let (w, h) = (t.width() as usize, t.height() as usize);
            let mut bytes = vec![0; w * h * 4];
            t.download(&mut bytes, w * 4);
            accent(&bytes, w, h)
        });
        let rule = match color {
            Some([r, g, b]) => format!(".lock {{ --lock-accent: rgb({r}, {g}, {b}); }}"),
            None => String::new(),
        };
        CSS.with(|c| c.load_from_string(&rule));
    });
}

/// The average color of a BGRA image (what `Texture::download` gives), made as
/// bright as its hue allows, then mixed with white so it reads on the dark lock.
/// `None` for a nearly black image.
fn accent(bgra: &[u8], w: usize, h: usize) -> Option<[u8; 3]> {
    // shortcut: a 32 x 32 grid of samples, not every pixel; plenty for one average.
    let mut sum = [0f64; 3];
    let mut n = 0f64;
    for y in (0..h).step_by((h / 32).max(1)) {
        for x in (0..w).step_by((w / 32).max(1)) {
            let p = (y * w + x) * 4;
            sum = [sum[0] + bgra[p + 2] as f64, sum[1] + bgra[p + 1] as f64, sum[2] + bgra[p] as f64];
            n += 1.0;
        }
    }
    let max = sum.iter().cloned().fold(0.0, f64::max) / n.max(1.0);
    if max < 8.0 {
        return None;
    }
    Some(sum.map(|c| ((c / n / max * 0.7 + 0.3) * 255.0).round() as u8))
}

/// The user's full name, or their login without one.
fn user_name() -> String {
    let real = glib::real_name().to_string_lossy().into_owned();
    if real.is_empty() || real == "Unknown" { glib::user_name().to_string_lossy().into_owned() } else { real }
}

/// The user's photo: `~/.face`, or the one GNOME Settings saves in AccountsService.
fn face() -> Option<gdk::Texture> {
    let user = glib::user_name();
    [glib::home_dir().join(".face"), std::path::Path::new("/var/lib/AccountsService/icons").join(user)]
        .iter()
        .find_map(|p| gdk::Texture::from_filename(p).ok())
}

/// The battery, in the top right corner. Hidden without one.
fn battery_row(battery: &Battery) -> gtk::Box {
    let row = gtk::Box::builder().spacing(6).halign(gtk::Align::End).margin_top(16).margin_end(20).css_classes(["lock-battery"]).build();
    let icon = gtk::Image::new();
    let label = gtk::Label::new(None);
    row.append(&icon);
    row.append(&label);
    let r = row.downgrade();
    battery.state.subscribe(move |s| {
        let Some(row) = r.upgrade() else { return };
        row.set_visible(s.present);
        icon.set_icon_name(Some(&s.icon));
        label.set_label(&format!("{:.0} %", s.percent));
    });
    row
}

/// Now playing: the cover, the title and the controls. Hidden without a player.
fn media_card(media: &Rc<Media>) -> gtk::Box {
    let card = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).margin_bottom(40).css_classes(["glass", "lock-media"]).build();
    let cover = gtk::Image::builder().pixel_size(48).css_classes(["cover"]).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let label = |class: &str| gtk::Label::builder().xalign(0.0).max_width_chars(28).ellipsize(gtk::pango::EllipsizeMode::End).css_classes([class]).build();
    let (title, artist) = (label("heading"), label("artist"));
    text.append(&title);
    text.append(&artist);
    let button = |icon: &str, tip: &str| {
        let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).css_classes(["flat", "circular"]).build();
        nirikara_core::widgets::name(&b, tip);
        b
    };
    let prev = button("media-skip-backward-symbolic", "Previous");
    let play = button("media-playback-start-symbolic", "Play");
    let next = button("media-skip-forward-symbolic", "Next");
    for w in [cover.upcast_ref::<gtk::Widget>(), text.upcast_ref(), prev.upcast_ref(), play.upcast_ref(), next.upcast_ref()] {
        card.append(w);
    }
    let m = media.clone();
    prev.connect_clicked(move |_| m.previous());
    let m = media.clone();
    play.connect_clicked(move |_| m.play_pause());
    let m = media.clone();
    next.connect_clicked(move |_| m.next());

    let (c, m) = (card.downgrade(), Rc::downgrade(media));
    let last_art = RefCell::new(None::<String>);
    let show = Rc::new(move || {
        let (Some(card), Some(m)) = (c.upgrade(), m.upgrade()) else { return };
        let Some(player) = m.shown() else { return card.set_visible(false) };
        card.set_visible(true);
        title.set_label(if player.title.is_empty() { &player.identity } else { &player.title });
        artist.set_label(&player.artist);
        artist.set_visible(!player.artist.is_empty());
        play.set_icon_name(if player.playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
        let tip = if player.playing { "Pause" } else { "Play" };
        play.set_tooltip_text(Some(tip));
        nirikara_core::widgets::name(&play, tip);
        prev.set_sensitive(player.can_prev);
        next.set_sensitive(player.can_next);
        // The cover only reloads when the URL changes.
        let key = format!("{}|{}", player.bus, player.art);
        if last_art.borrow().as_ref() != Some(&key) {
            set_cover(&cover, &player.art);
            last_art.replace(Some(key));
        }
    });
    let s = show.clone();
    media.players.subscribe(move |_| s());
    media.current.subscribe(move |_| show());
    card
}

#[cfg(test)]
mod tests {
    #[test]
    fn accent_is_the_bright_average() {
        // Two pixels, BGRA: dark blue and darker blue average to a blue.
        let img = [100, 20, 0, 255, 60, 20, 0, 255];
        assert_eq!(super::accent(&img, 2, 1), Some([77, 121, 255]));
        assert_eq!(super::accent(&[0, 0, 0, 255], 1, 1), None, "black has no hue");
    }
}
