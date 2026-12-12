//! niri-gtk-shell: a discreet GNOME-like shell for niri.
//!
//! `niri-gtk-shell` starts the shell. Pages open through app actions
//! (`launcher`, `quick-settings`, `calendar`, `power-menu`, `quit`),
//! exported by GApplication on D-Bus. Keybinds can call them with
//! `busctl` (fast), or run `niri-gtk-shell <action>` (slower: a new process).

mod icons;
mod island;
mod layer;
mod panels;
mod shell;
mod style;
mod widgets;
mod wings;

use adw::prelude::*;
use gtk::{gio, glib};
use island::Page;
use std::rc::Rc;

const PAGES: [(&str, Page); 4] = [
    ("launcher", Page::Launcher),
    ("quick-settings", Page::QuickSettings),
    ("calendar", Page::Calendar),
    ("power-menu", Page::Power),
];

/// One app action per page, plus `quit`.
fn add_actions(app: &adw::Application, shell: &Rc<shell::Shell>) {
    for (name, page) in PAGES {
        let action = gio::SimpleAction::new(name, None);
        let shell = shell.clone();
        action.connect_activate(move |_, _| shell.toggle(page));
        app.add_action(&action);
    }
    let quit = gio::SimpleAction::new("quit", None);
    let a = app.clone();
    quit.connect_activate(move |_, _| a.quit());
    app.add_action(&quit);
}

fn main() -> glib::ExitCode {
    let app = adw::Application::new(Some("dev.nirigtk.Shell"), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    // Startup runs once, in the main instance only.
    app.connect_startup(|app| add_actions(app, &shell::Shell::new(app)));
    app.connect_command_line(|app, cmdline| {
        let args = cmdline.arguments();
        match args.get(1).and_then(|a| a.to_str()) {
            None => {}
            Some(name) if app.has_action(name) => app.activate_action(name, None),
            Some(other) => {
                eprintln!("unknown command {other:?}\nusage: niri-gtk-shell [launcher|quick-settings|calendar|power-menu|quit]");
                return glib::ExitCode::FAILURE;
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}
