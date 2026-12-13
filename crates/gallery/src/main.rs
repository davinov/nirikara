//! niri-gtk-shell-gallery: a "storybook" for the shell's components.
//!
//! The real components run in a normal window, on fake services:
//! nothing touches the system. `style.css` reloads on each save.

mod knobs;
mod lock;
mod settings;
mod stage;
mod stories;

use adw::prelude::*;
use gtk::glib;
use niri_shell_core::Shell;

fn build(app: &adw::Application) {
    let shell = Shell::headless(app, &niri_shell_modules::with_plugins());
    shell.style().watch_source();

    let css = gtk::CssProvider::new();
    css.load_from_string(".gallery-window { border-radius: 12px; box-shadow: 0 4px 18px rgba(0, 0, 0, 0.45); }");
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("a display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let stage = stage::Stage::new(&shell);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&stories::sidebar(&stage));
    content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    content.append(&stage.overlay);
    content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    content.append(&knobs::panel(&shell));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    adw::ApplicationWindow::builder()
        .application(app)
        .title("Shell Gallery")
        .default_width(1400)
        .default_height(820)
        .maximized(true)
        .content(&toolbar)
        .build()
        .present();
}

fn main() -> glib::ExitCode {
    // Before anything starts a service.
    niri_shell_core::enable_fake();
    // Plugins read it to show fake data. SAFETY: no other thread runs yet.
    unsafe { std::env::set_var(niri_gtk_shell_plugin::GALLERY_ENV, "1") };
    let app = adw::Application::new(Some("dev.nirigtk.Gallery"), Default::default());
    app.connect_activate(|app| match app.active_window() {
        Some(w) => w.present(),
        None => build(app),
    });
    app.run()
}
