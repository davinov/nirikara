//! niri-gtk-shell: a discreet GNOME-like shell for niri.
//!
//! `niri-gtk-shell` starts the shell. Island pages open through app actions
//! (`launcher`, `clipboard`, `quick-settings`, `calendar`, `power-menu`, and `quit`),
//! exported by GApplication on D-Bus. Keybinds can call them with
//! `gapplication action` (fast), or run `niri-gtk-shell <action>` (slower: a new process).

use adw::prelude::*;
use gtk::{gio, glib};
use niri_shell_core::Shell;
use std::rc::Rc;

/// `quit`. The shell adds one action per island page itself.
fn add_actions(app: &adw::Application, shell: Rc<Shell>) {
    // Lives as long as the app.
    std::mem::forget(shell);
    let quit = gio::SimpleAction::new("quit", None);
    let a = app.clone();
    quit.connect_activate(move |_, _| a.quit());
    app.add_action(&quit);
}

fn main() -> glib::ExitCode {
    let app = adw::Application::new(Some("dev.nirigtk.Shell"), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    // Startup runs once, in the main instance only.
    app.connect_startup(|app| add_actions(app, Shell::new(app, &niri_shell_modules::with_plugins())));
    app.connect_command_line(|app, cmdline| {
        let args = cmdline.arguments();
        match args.get(1).and_then(|a| a.to_str()) {
            None => {}
            Some(name) if app.has_action(name) => app.activate_action(name, None),
            Some(other) => {
                let names = app.list_actions().join("|");
                eprintln!("unknown command {other:?}\nusage: niri-gtk-shell [{names}]");
                return glib::ExitCode::FAILURE;
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}
