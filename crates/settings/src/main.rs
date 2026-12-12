//! niri-gtk-shell-settings: edits the shell config file.
//! The shell watches the file and applies changes at once.

use adw::prelude::*;
use gtk::{gio, glib};
use niri_gtk_shell_settings::{Backend, window};

fn main() -> glib::ExitCode {
    let app = adw::Application::new(Some("dev.nirigtk.Settings"), gio::ApplicationFlags::empty());
    app.connect_activate(|app| match app.active_window() {
        Some(w) => w.present(),
        None => window(app, Backend::real()).present(),
    });
    app.run()
}
