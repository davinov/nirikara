//! niri-gtk-shell-settings: edits the shell config file.
//! The shell watches the file and applies changes at once.
//! `--module <id>` opens that module's options (the Monitor page's "Alerts…").
//! `--print-binds` prints the shell's niri binds and exits (for scripts/nested.sh).

use adw::prelude::*;
use gtk::{gio, glib};
use niri_gtk_shell_settings::{Backend, print_binds, show_module, window};

fn main() -> glib::ExitCode {
    if std::env::args().any(|a| a == "--print-binds") {
        print!("{}", print_binds());
        return glib::ExitCode::SUCCESS;
    }
    let app = adw::Application::new(Some("dev.nirigtk.Settings"), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    // Runs in the first instance, also for a second launch.
    app.connect_command_line(|app, cmd| {
        let args: Vec<String> = cmd.arguments().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let w = match app.active_window().and_downcast::<adw::ApplicationWindow>() {
            Some(w) => w,
            None => window(app, Backend::real()),
        };
        if let Some(id) = args.iter().position(|a| a == "--module").and_then(|i| args.get(i + 1)) {
            show_module(id);
        }
        w.present();
        glib::ExitCode::SUCCESS
    });
    app.run()
}
