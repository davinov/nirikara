//! The settings window. The binary edits the real config file and GNOME
//! settings; the gallery passes fake storage through [`Backend`].

mod accent;
mod binds;
mod fonts;
mod keyboard;
mod modules;
mod sidebar;

use adw::prelude::*;
use gtk::{gio, glib};
use nirikara_config::Config;
use nirikara_core::prefs::{Prefs, entry_row, group, set, spin_row, switch_row};
use sidebar::Panel;
use std::rc::Rc;

pub use nirikara_core::prefs::Edit;

/// The shell's binds as niri KDL, from the config file: what the Keyboard
/// page writes. The nested script includes it.
pub fn print_binds() -> String {
    let c = Config::load();
    binds::render(&c.keybindings, &c.modules.disabled)
}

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

/// The About page's top: the name, version and what it is, centered.
fn about_header() -> adw::PreferencesGroup {
    let name = gtk::Label::builder().label("nirikara").css_classes(["title-1"]).build();
    let version = gtk::Label::builder()
        .label(format!("Version {}", env!("CARGO_PKG_VERSION")))
        .css_classes(["dim-label"])
        .build();
    let what = gtk::Label::builder()
        .label("A discreet desktop shell for niri, with a dynamic island.")
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(6)
        .build();
    let header = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(12).margin_bottom(12).build();
    for w in [&name, &version, &what] {
        header.append(w);
    }
    let g = adw::PreferencesGroup::new();
    g.add(&header);
    g
}

/// A row with a value on the right, which can be selected and copied.
fn info(title: &str, value: &str) -> adw::ActionRow {
    let label = gtk::Label::builder().label(value).selectable(true).css_classes(["dim-label"]).build();
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&label);
    row
}

/// Rows into groups by title, in order, on `page`.
pub(crate) fn add_groups(page: &adw::PreferencesPage, rows: &[(&'static str, &'static str, &'static str, gtk::Widget)]) {
    let mut groups: Vec<(&str, adw::PreferencesGroup)> = Vec::new();
    for (_, _, title, row) in rows {
        let g = match groups.iter().find(|(t, _)| t == title) {
            Some((_, g)) => g.clone(),
            None => {
                let g = adw::PreferencesGroup::builder().title(*title).build();
                page.add(&g);
                groups.push((title, g.clone()));
                g
            }
        };
        g.add(row);
    }
}

/// Shows module `id`'s page.
pub fn show_module(id: &str) {
    sidebar::select(&format!("module:{id}"));
}

pub fn window(app: &adw::Application, backend: Backend) -> adw::ApplicationWindow {
    let split = content(backend, true);
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Shell Settings")
        .default_width(900)
        .default_height(720)
        .width_request(360)
        .height_request(300)
        .content(&split)
        .build();
    // Narrow: one pane at a time, like GNOME Settings.
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MaxWidth, 640.0, adw::LengthUnit::Sp));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);
    window
}

/// The window's content. `in_window` false hides the close button, for the gallery,
/// where it would close the gallery's own window.
pub fn content(backend: Backend, in_window: bool) -> adw::NavigationSplitView {
    let c = &backend.config;
    let e = &backend.edit;
    let page = adw::PreferencesPage::new();
    let about = adw::PreferencesPage::new();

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
    let ears = switch_row("Curved Corners", c.appearance.ears, set(e, |c, on: bool| c.appearance.ears = on));
    ears.set_subtitle("When attached, the glass curves into the screen edge");
    attached.bind_property("active", &ears, "sensitive").sync_create().build();
    appearance.push(attached.upcast());
    appearance.push(ears.upcast());
    let dark = switch_row("Always Dark", c.appearance.always_dark, set(e, |c, on: bool| c.appearance.always_dark = on));
    dark.set_subtitle("Like GNOME, the shell stays dark in light style too");
    appearance.push(dark.upcast());
    let light =
        switch_row("Glass Light", c.appearance.glass_light, set(e, |c, on: bool| c.appearance.glass_light = on));
    light.set_subtitle("A faint light and a light rim on the glass");
    appearance.push(light.upcast());
    let refs: Vec<&gtk::Widget> = appearance.iter().collect();
    page.add(&group("Appearance", None, &refs));
    if let Some(gs) = &gnome {
        page.add(&accent::group(gs));
        page.add(&fonts::group(gs));
    }

    let clock = entry_row("Clock Format", &c.clock.format, set(e, |c, t: String| c.clock.format = t));
    page.add(&group("Clock", Some("strftime syntax, for example %H:%M or %a %e %b  %H:%M"), &[clock.upcast_ref()]));

    // The modules' options: Appearance rows, pages of their own, and module pages.
    let mut prefs = Prefs::new(c.clone(), e.clone());
    let modules = nirikara_modules::with_plugins();
    for m in &modules {
        prefs.module = m.id;
        (m.prefs)(&mut prefs);
    }
    let appearance_rows: Vec<_> = prefs.rows.iter().filter(|r| r.1 == "appearance").cloned().collect();
    add_groups(&page, &appearance_rows);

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
    about.add(&about_header());
    let niri = std::process::Command::new("niri")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("niri ").to_string())
        .unwrap_or_else(|| "Not found".into());
    let gtk_version = format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version());
    let adw_version = format!("{}.{}.{}", adw::major_version(), adw::minor_version(), adw::micro_version());
    let system = [info("niri", &niri), info("GTK", &gtk_version), info("libadwaita", &adw_version)];
    let refs: Vec<&gtk::Widget> = system.iter().map(|r| r.upcast_ref()).collect();
    about.add(&group("System", None, &refs));
    about.add(&group("Files", None, &[path.upcast_ref()]));
    about.add(&group("Project", None, &[info("License", env!("CARGO_PKG_LICENSE")).upcast_ref()]));

    // GNOME Settings' layout: every page in one sidebar, with search.
    // A module with a page of its own (Background) shows it at the top, switch first.
    let shortcuts = keyboard::Shortcuts::new(c, e, backend.niri_binds);
    let (main, rest): (Vec<Panel>, Vec<Panel>) = modules
        .iter()
        .map(|m| {
            let own = prefs.pages.iter().find(|p| p.0 == m.id).map(|p| (p.2, p.3, &p.4));
            modules::panel(m, &prefs.rows, own, &shortcuts, c, e)
        })
        .partition(|p| p.section == sidebar::Section::Main);
    let mut panels = vec![Panel::main("appearance", "Appearance", "preferences-desktop-appearance-symbolic", &page)];
    panels.extend(main);
    let keys = shortcuts.page();
    panels.push(Panel::main("keyboard", "Keyboard", "input-keyboard-symbolic", &keys));
    panels.push(Panel::main("about", "About", "help-about-symbolic", &about));
    panels.extend(rest);
    sidebar::build(panels, in_window)
}
