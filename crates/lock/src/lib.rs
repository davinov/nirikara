//! The lock screen's view: the blurred wallpaper, the clock, the date and a
//! password field. The lock binary shows it on every screen; the gallery shows it too.

use gtk::prelude::*;
use gtk::{gdk, glib};
use niri_shell_modules::background::Background;
use std::rc::Rc;

pub mod auth;

pub struct View {
    pub root: gtk::Widget,
    pub entry: gtk::PasswordEntry,
    status: gtk::Label,
}

impl View {
    pub fn new(background: &Background) -> Rc<Self> {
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
            .build();
        column.append(&time);
        column.append(&date);
        entry.set_margin_top(48);
        column.append(&entry);
        column.append(&status);

        let root = gtk::Overlay::builder().child(&wallpaper).css_classes(["lock"]).build();
        // The blur spills over the edges: clip it.
        root.set_overflow(gtk::Overflow::Hidden);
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

        Rc::new(Self { root: root.upcast(), entry, status })
    }

    /// Calls `f` with the typed password when Enter is pressed. The field is
    /// cleared and disabled until [`View::done`].
    pub fn connect_submit(self: &Rc<Self>, f: impl Fn(String) + 'static) {
        let this = self.clone();
        self.entry.connect_activate(move |e| {
            let password = e.text().to_string();
            if password.is_empty() {
                return;
            }
            e.set_text("");
            e.set_sensitive(false);
            this.status.set_label("");
            f(password);
        });
    }

    /// The check is over: shows `error` if any, and gives the field back.
    pub fn done(&self, error: Option<&str>) {
        self.status.set_label(error.unwrap_or(""));
        self.entry.set_sensitive(true);
        self.entry.grab_focus();
    }

    pub fn hint(&self, text: &str) {
        self.status.set_label(text);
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
