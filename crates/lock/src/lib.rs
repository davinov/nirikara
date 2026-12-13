//! The lock screen's view: the blurred wallpaper, the clock, the date and a
//! password field. The lock binary shows it on every screen; the gallery shows it too.

use gtk::prelude::*;
use gtk::{gdk, glib};
use niri_shell_core::auth::Conversation;
use niri_shell_modules::background::Background;
use std::rc::Rc;

pub mod auth;
pub mod shots;

/// Length of the lock and unlock animations, in ms. Matches style.css.
const ANIMATION_MS: u64 = 400;

pub struct View {
    pub root: gtk::Widget,
    pub entry: gtk::PasswordEntry,
    /// The field, a spinner while PAM checks, or nothing while PAM only talks.
    field: gtk::Stack,
    status: gtk::Label,
}

impl View {
    /// `shot` is the screen as it was before locking. The view starts as that
    /// screen, then [`View::show`] blurs it into the lock screen.
    pub fn new(background: &Background, shot: Option<&gdk::Texture>) -> Rc<Self> {
        load_css();
        let wallpaper = background.widget();
        wallpaper.add_css_class("lock-wallpaper");

        let time = gtk::Label::builder().css_classes(["lock-clock"]).build();
        let date = gtk::Label::builder().css_classes(["lock-date"]).build();
        let entry = gtk::PasswordEntry::builder()
            .placeholder_text("Password")
            .width_request(280)
            .halign(gtk::Align::Center)
            .css_classes(["lock-entry"])
            .build();
        let status = gtk::Label::builder().css_classes(["lock-status"]).build();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["lock-column"])
            .build();
        column.append(&time);
        column.append(&date);
        // Homogeneous: the column keeps its size whatever shows.
        let field = gtk::Stack::builder().margin_top(48).transition_type(gtk::StackTransitionType::Crossfade).build();
        field.add_named(&entry, Some("entry"));
        field.add_named(&gtk::Spinner::builder().spinning(true).width_request(24).height_request(24).build(), Some("busy"));
        field.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("none"));
        column.append(&field);
        column.append(&status);

        // Black under everything: without a screenshot, the lock fades in from black.
        let root = gtk::Overlay::builder().css_classes(["lock"]).build();
        // The blur spills over the edges: clip it.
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

        let tick = move || {
            if let Ok(now) = glib::DateTime::now_local() {
                time.set_label(&now.format("%H:%M").unwrap_or_default());
                date.set_label(&now.format("%A %e %B").unwrap_or_default());
            }
        };
        tick();
        let alive = root.downgrade();
        glib::timeout_add_seconds_local(1, move || {
            if alive.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            tick();
            glib::ControlFlow::Continue
        });

        // Escape clears the field.
        let keys = gtk::EventControllerKey::new();
        let e = entry.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                e.set_text("");
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(keys);

        Rc::new(Self { root: root.upcast(), entry, field, status })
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
