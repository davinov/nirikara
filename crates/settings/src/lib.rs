//! The settings window. The binary edits the real config file and GNOME
//! settings; the gallery passes fake storage through [`Backend`].

mod accent;
mod background;
mod fonts;

use adw::prelude::*;
use gtk::{gio, glib};
use niri_shell_config::Config;
use std::rc::Rc;

/// Saves one change to the config.
pub type Edit = Rc<dyn Fn(&mut dyn FnMut(&mut Config))>;

/// Where the settings window reads and writes.
pub struct Backend {
    /// The config shown when the window opens.
    pub config: Config,
    pub edit: Edit,
    /// GNOME's interface settings (dark style, accent, fonts). `None` if the schema is missing.
    pub gnome: Option<gio::Settings>,
    /// Shown in the About group.
    pub file: String,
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
        }
    }
}

/// A setter for one config field, for the row callbacks.
fn set<T: Clone + 'static>(edit: &Edit, f: impl Fn(&mut Config, T) + 'static) -> impl Fn(T) + 'static {
    let edit = edit.clone();
    move |v: T| edit(&mut |c| f(c, v.clone()))
}

fn switch_row(title: &str, active: bool, on_change: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    row.connect_active_notify(move |r| on_change(r.is_active()));
    row
}

fn spin_row(title: &str, min: f64, max: f64, step: f64, value: f64, on_change: impl Fn(f64) + 'static) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    row.set_value(value);
    row.connect_value_notify(move |r| on_change(r.value()));
    row
}

fn entry_row(title: &str, text: &str, on_apply: impl Fn(String) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).text(text).show_apply_button(true).build();
    row.connect_apply(move |r| on_apply(r.text().to_string()));
    row
}

fn group(title: &str, description: Option<&str>, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    g.set_description(description);
    for r in rows {
        g.add(*r);
    }
    g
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
    let notifications = adw::PreferencesPage::new();

    // Dark style and accent color are system settings, shared with every app.
    let gnome = backend.gnome.clone();
    let mut appearance: Vec<gtk::Widget> = Vec::new();
    if let Some(gs) = gnome.clone() {
        let dark = switch_row("Dark Style", gs.string("color-scheme") == "prefer-dark", move |on| {
            let _ = gs.set_string("color-scheme", if on { "prefer-dark" } else { "default" });
        });
        appearance.push(dark.upcast());
    }
    let opacity = spin_row(
        "Background Opacity",
        0.0,
        1.0,
        0.05,
        c.appearance.opacity,
        set(e, |c, v: f64| c.appearance.opacity = v),
    );
    opacity.set_subtitle("Lower values show more of the blur");
    opacity.set_digits(2);
    appearance.push(opacity.upcast());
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

    let ws = switch_row("Workspaces", c.wings.workspaces, set(e, |c, on: bool| c.wings.workspaces = on));
    let tray = switch_row("System Tray", c.wings.tray, set(e, |c, on: bool| c.wings.tray = on));
    shell.add(&group(
        "Wings",
        Some("The small pills beside the island: workspaces on the left edge, tray at the top right"),
        &[ws.upcast_ref(), tray.upcast_ref()],
    ));

    let timeout = spin_row(
        "Popup Duration (seconds)",
        1.0,
        60.0,
        1.0,
        c.notifications.timeout_secs.into(),
        set(e, |c, v: f64| c.notifications.timeout_secs = v as u32),
    );
    let dnd = switch_row(
        "Do Not Disturb",
        c.notifications.do_not_disturb,
        set(e, |c, on: bool| c.notifications.do_not_disturb = on),
    );
    notifications.add(&group("Notifications", None, &[timeout.upcast_ref(), dnd.upcast_ref()]));

    let lock = entry_row("Lock Command", &c.commands.lock, set(e, |c, t: String| c.commands.lock = t));
    shell.add(&group("Commands", None, &[lock.upcast_ref()]));

    let path = adw::ActionRow::builder()
        .title("Config File")
        .subtitle(glib::markup_escape_text(&backend.file))
        .subtitle_selectable(true)
        .build();
    shell.add(&group("About", None, &[path.upcast_ref()]));

    // GNOME-style tabs: the switcher sits in the header bar.
    let stack = adw::ViewStack::new();
    stack.add_titled_with_icon(&page, Some("appearance"), "Appearance", "applications-graphics-symbolic");
    stack.add_titled_with_icon(
        &background::page(c, e),
        Some("background"),
        "Background",
        "preferences-desktop-wallpaper-symbolic",
    );
    stack.add_titled_with_icon(&shell, Some("shell"), "Shell", "view-grid-symbolic");
    stack.add_titled_with_icon(
        &notifications,
        Some("notifications"),
        "Notifications",
        "preferences-system-notifications-symbolic",
    );
    let header =
        adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(in_window).build();
    header.set_title_widget(Some(
        &adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build(),
    ));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&stack));
    toolbar
}
