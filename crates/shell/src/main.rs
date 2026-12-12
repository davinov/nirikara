//! niri-gtk-shell: a discreet GNOME-like shell for niri.
//!
//! `niri-gtk-shell` starts the shell. A second call with a command
//! (`launcher`, `quick-settings`, `calendar`, `power-menu`, `quit`)
//! is forwarded to the running shell by GApplication over D-Bus.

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
use std::cell::OnceCell;
use std::rc::Rc;

const USAGE: &str = "usage: niri-gtk-shell [launcher|quick-settings|calendar|power-menu|quit]";

fn main() -> glib::ExitCode {
    let app = adw::Application::new(Some("dev.nirigtk.Shell"), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let shell: OnceCell<Rc<shell::Shell>> = OnceCell::new();
    app.connect_command_line(move |app, cmdline| {
        let shell = shell.get_or_init(|| shell::Shell::new(app));
        let args = cmdline.arguments();
        let command = args.get(1).and_then(|a| a.to_str());
        match command {
            None => {}
            Some("launcher") => shell.toggle(Page::Launcher),
            Some("quick-settings") => shell.toggle(Page::QuickSettings),
            Some("calendar") => shell.toggle(Page::Calendar),
            Some("power-menu") => shell.toggle(Page::Power),
            Some("quit") => app.quit(),
            Some(other) => {
                eprintln!("unknown command {other:?}\n{USAGE}");
                return glib::ExitCode::FAILURE;
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}
