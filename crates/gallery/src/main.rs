//! niri-gtk-shell-gallery: a "storybook" for the shell's components.
//!
//! The real components run in a normal window, on fake services:
//! nothing touches the system. `style.css` reloads on each save.

mod fake;
mod hardware;
mod knobs;
mod stories;

use adw::prelude::*;
use gtk::glib;
use niri_gtk_shell::shell::Shell;
use niri_gtk_shell::wings;
use std::rc::Rc;

/// A fake output: a gradient "wallpaper" with the island and the wings on top.
fn stage(shell: &Rc<Shell>) -> (gtk::Overlay, Rc<niri_gtk_shell::island::Island>) {
    // Big enough for the widest panel (calendar) and the tallest (quick settings).
    let wallpaper = gtk::Box::builder()
        .css_classes(["gallery-wallpaper"])
        .hexpand(true)
        .vexpand(true)
        .width_request(700)
        .height_request(600)
        .build();
    let overlay = gtk::Overlay::builder().child(&wallpaper).build();

    let island = shell.embed_island();
    island.root.set_halign(gtk::Align::Center);
    island.root.set_valign(gtk::Align::Start);
    island.root.set_margin_top(6);
    overlay.add_overlay(&island.root);

    let left = wings::pill();
    wings::workspaces::build(shell, &left, Some(fake::OUTPUT.into()));
    // The fake tray has no items (they need a real app), so this pill stays hidden.
    let right = wings::pill();
    wings::tray::build(shell, &right);
    let r = right.clone();
    shell.services.tray.items.subscribe(move |items| r.set_visible(!items.is_empty()));
    for (pill, align) in [(left, gtk::Align::Start), (right, gtk::Align::End)] {
        pill.set_halign(align);
        pill.set_valign(gtk::Align::Start);
        pill.set_margin_top(6);
        pill.set_margin_start(6);
        pill.set_margin_end(6);
        overlay.add_overlay(&pill);
    }
    (overlay, island)
}

fn build(app: &adw::Application) {
    let shell = Shell::headless(app);
    shell.style().watch_source();
    fake::fill(&shell);

    let css = gtk::CssProvider::new();
    css.load_from_string(".gallery-wallpaper { background: linear-gradient(135deg, #3d5a80, #98c1d9 45%, #ee6c4d); }");
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().expect("a display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let (stage, island) = stage(&shell);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&stories::sidebar(&shell, &island));
    content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    content.append(&stage);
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
    niri_shell_services::enable_fake();
    let app = adw::Application::new(Some("dev.nirigtk.Gallery"), Default::default());
    app.connect_activate(|app| match app.active_window() {
        Some(w) => w.present(),
        None => build(app),
    });
    app.run()
}
