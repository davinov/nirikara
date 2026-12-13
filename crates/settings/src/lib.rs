//! The settings window. The binary edits the real config file and GNOME
//! settings; the gallery passes fake storage through [`Backend`].

mod accent;
mod binds;
mod fonts;
mod keyboard;

use adw::prelude::*;
use gtk::{gio, glib};
use niri_shell_config::Config;
use niri_shell_core::prefs::{Prefs, entry_row, group, set, spin_row, switch_row};
use std::rc::Rc;

pub use niri_shell_core::prefs::Edit;

/// Where the settings window reads and writes.
pub struct Backend {
    /// The config shown when the window opens.
    pub config: Config,
    pub edit: Edit,
    /// GNOME's interface settings (dark style, accent, fonts). `None` if the schema is missing.
    pub gnome: Option<gio::Settings>,
    /// Shown in the About group.
    pub file: String,
    /// Writes the keybindings to niri's config folder. False in the gallery.
    pub niri_binds: bool,
}

pub const GNOME_SCHEMA: &str = "org.gnome.desktop.interface";

impl Backend {
    /// The real config file and the real GNOME settings.
    pub fn real() -> Self {
        let gnome = gio::SettingsSchemaSource::default()
            .and_then(|s| s.lookup(GNOME_SCHEMA, true))
            .map(|_| gio::Settings::new(GNOME_SCHEMA));
        Backend {
            config: Config::load(),
            // Re-reads the file before each change, so edits made by the shell
            // (like Do Not Disturb) are not overwritten.
            edit: Rc::new(|f| {
                let mut c = Config::load();
                f(&mut c);
                if let Err(e) = c.save() {
                    eprintln!("cannot save {}: {e}", Config::path().display());
                }
            }),
            gnome,
            file: Config::path().display().to_string(),
            niri_binds: true,
        }
    }
}

pub fn window(app: &adw::Application, backend: Backend) -> adw::ApplicationWindow {
    adw::ApplicationWindow::builder()
        .application(app)
        .title("Shell Settings")
        .default_width(560)
        .default_height(720)
        .content(&content(backend, true))
        .build()
}

/// The window's content. `in_window` false hides the close button, for the gallery,
/// where it would close the gallery's own window.
pub fn content(backend: Backend, in_window: bool) -> adw::ToolbarView {
    let c = &backend.config;
    let e = &backend.edit;
    let page = adw::PreferencesPage::new();
    let shell = adw::PreferencesPage::new();

    // Dark style and accent color are system settings, shared with every app.
    let gnome = backend.gnome.clone();
    let mut appearance: Vec<gtk::Widget> = Vec::new();
    if let Some(gs) = gnome.clone() {
        let dark = switch_row("Dark Style", gs.string("color-scheme") == "prefer-dark", move |on| {
            let _ = gs.set_string("color-scheme", if on { "prefer-dark" } else { "default" });
        });
        appearance.push(dark.upcast());
    }
    // Two linked values: Open never goes below Idle. Moving one past the other pushes it.
    let opacity =
        spin_row("Glass Opacity", 0.0, 1.0, 0.05, c.appearance.opacity, set(e, |c, v: f64| c.appearance.opacity = v));
    opacity.set_subtitle("The island and wings at rest. Lower values show more of the blur");
    opacity.set_digits(2);
    let open = spin_row(
        "Glass Opacity When Open",
        0.0,
        1.0,
        0.05,
        c.appearance.opacity_open.max(c.appearance.opacity),
        set(e, |c, v: f64| c.appearance.opacity_open = v),
    );
    open.set_subtitle("The island while it shows a panel or a notification");
    open.set_digits(2);
    let o = open.clone();
    opacity.connect_value_notify(move |idle| {
        if o.value() < idle.value() {
            o.set_value(idle.value());
        }
    });
    let i = opacity.clone();
    open.connect_value_notify(move |open| {
        if i.value() > open.value() {
            i.set_value(open.value());
        }
    });
    appearance.push(opacity.upcast());
    appearance.push(open.upcast());
    let attached =
        switch_row("Attached to Screen Edges", c.appearance.attached, set(e, |c, on: bool| c.appearance.attached = on));
    attached.set_subtitle("The island and wings touch the edge instead of floating");
    appearance.push(attached.upcast());
    let refs: Vec<&gtk::Widget> = appearance.iter().collect();
    page.add(&group("Appearance", None, &refs));
    if let Some(gs) = &gnome {
        page.add(&accent::group(gs));
        page.add(&fonts::group(gs));
    }

    let clock = entry_row("Clock Format", &c.clock.format, set(e, |c, t: String| c.clock.format = t));
    shell.add(&group("Clock", Some("strftime syntax, for example %H:%M or %a %e %b  %H:%M"), &[clock.upcast_ref()]));

    // The modules' options: rows in the tabs above, or tabs of their own.
    let mut prefs = Prefs::new(c.clone(), e.clone());
    for m in niri_shell_modules::with_plugins() {
        (m.prefs)(&mut prefs);
    }
    let mut groups: Vec<(&str, &str, adw::PreferencesGroup)> = Vec::new();
    for (tab, title, row) in &prefs.rows {
        let g = match groups.iter().find(|(t, n, _)| t == tab && n == title) {
            Some((_, _, g)) => g.clone(),
            None => {
                let g = adw::PreferencesGroup::builder().title(*title).build();
                (if *tab == "appearance" { &page } else { &shell }).add(&g);
                groups.push((tab, title, g.clone()));
                g
            }
        };
        g.add(row);
    }

    // A switch per module. The shell stops or starts it at once.
    let modules = adw::PreferencesGroup::builder()
        .title("Modules")
        .description("A module that is off does not run at all. A change applies at once.")
        .build();
    for m in niri_shell_modules::with_plugins() {
        let on = !c.modules.disabled.iter().any(|d| d == m.id);
        let row = switch_row(
            m.title,
            on,
            set(e, move |c, on: bool| {
                c.modules.disabled.retain(|d| d != m.id);
                if !on {
                    c.modules.disabled.push(m.id.to_string());
                }
            }),
        );
        modules.add(&row);
    }
    shell.add(&modules);

    let path = adw::ActionRow::builder()
        .title("Config File")
        .subtitle(glib::markup_escape_text(&backend.file))
        .subtitle_selectable(true)
        .build();
    // The gallery has no file on disk: only a real path opens.
    if std::path::Path::new(&backend.file).is_absolute() {
        path.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        path.set_activatable(true);
        let file = gio::File::for_path(&backend.file);
        path.connect_activated(move |row| {
            let window = row.root().and_downcast::<gtk::Window>();
            gtk::FileLauncher::new(Some(&file)).launch(window.as_ref(), gio::Cancellable::NONE, |r| {
                if let Err(e) = r {
                    eprintln!("cannot open the config file: {e}");
                }
            });
        });
    }
    shell.add(&group("About", None, &[path.upcast_ref()]));

    // GNOME-style tabs: the switcher sits in the header bar.
    let stack = adw::ViewStack::new();
    stack.add_titled_with_icon(&page, Some("appearance"), "Appearance", "applications-graphics-symbolic");
    for (name, title, icon, p) in &prefs.pages {
        stack.add_titled_with_icon(p, Some(name), title, icon);
    }
    stack.add_titled_with_icon(&shell, Some("shell"), "Shell", "view-grid-symbolic");
    let keys = keyboard::page(&c.keybindings, e, backend.niri_binds);
    stack.add_titled_with_icon(&keys, Some("keyboard"), "Keyboard", "input-keyboard-symbolic");
    let header =
        adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(in_window).build();
    header.set_title_widget(Some(
        &adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Narrow).build(),
    ));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&stack));
    toolbar
}
