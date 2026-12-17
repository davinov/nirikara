//! A nirikara plugin: how much of your AI plans is left, from
//! [ai-usagebar](https://github.com/akitaonrails/ai-usagebar), which knows
//! many providers (Claude, Codex, Copilot, Cursor, Z.ai, Mistral, DeepSeek…).
//! - Wing item, next to the tray: the share left of the tightest limit. It turns
//!   orange, then red, when a limit is nearly used up. A hover shows each limit,
//!   and a click opens the page.
//! - Island page: each provider, each limit, and when it resets. It follows
//!   each new fetch.
//! - Settings: a link to ai-usagebar's config file, where you pick the
//!   providers, and how often to fetch, saved in that same file.
//!
//! Built as `libaiusage.so`; install it next to `aiusage.plugin`. ai-usagebar
//! is a library here, so it lives in this plugin, not in the shell.
//! In the gallery, nothing is fetched: a knob picks a fake state.

mod gallery;
mod report;
mod service;

use adw::prelude::*;
use gtk::glib::{self, subclass::prelude::*};
use gtk::gio;
use nirikara_plugin::{Extension, Point, implement, is_gallery};
use report::{Level, Report};
use service::{State, Usage};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

/// The page's app action: the plugin's module id (see the plugin API).
const PAGE: &str = "plugin.aiusage";

/// GNOME's "ai-slop" icon, from the Icon Library dev kit (CC0). It is not
/// installed with Adwaita, so the plugin carries it.
const ICON_SVG: &str = include_str!("ai-slop-symbolic.svg");

/// The icon that follows the text color. GTK recolors an icon
/// file whose name ends in `-symbolic.svg`, so it is written once to the
/// session's runtime folder.
fn icon() -> gio::Icon {
    thread_local! {
        static ICON: gio::Icon = {
            let path = glib::user_runtime_dir().join("nirikara-ai-usage-symbolic.svg");
            if std::fs::read_to_string(&path).ok().as_deref() != Some(ICON_SVG) {
                let _ = std::fs::write(&path, ICON_SVG);
            }
            gio::FileIcon::new(&gio::File::for_path(path)).upcast()
        };
    }
    ICON.with(Clone::clone)
}

/// Opens (or closes) the page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}

fn now() -> i64 {
    glib::real_time() / 1_000_000
}

/// "62 % left".
fn left_text(left: u16) -> String {
    format!("{left} % left")
}

/// The hover preview: each provider and its limits, with a small bar each, so
/// the page need not open. Built at each hover, so reset times are current.
fn preview(report: &Report) -> gtk::Widget {
    let now = now();
    let grid = gtk::Grid::builder().column_spacing(8).row_spacing(4).margin_top(4).margin_bottom(4).build();
    let mut y = 0;
    for p in &report.entries {
        let head = gtk::Label::builder().label(p.title()).css_classes(["heading"]).xalign(0.0).build();
        // Some space above each provider but the first.
        head.set_margin_top(if y == 0 { 0 } else { 6 });
        grid.attach(&head, 0, y, 4, 1);
        y += 1;
        let limits = p.limits();
        let note = match &p.error {
            Some(e) => Some(e.as_str()),
            None if limits.is_empty() => Some("No limits"),
            None => None,
        };
        if let Some(note) = note {
            let l = gtk::Label::builder().label(note).css_classes(["dim-label"]).xalign(0.0).wrap(true).max_width_chars(40).build();
            grid.attach(&l, 0, y, 4, 1);
            y += 1;
            continue;
        }
        for m in limits {
            let left = m.left();
            let name = gtk::Label::builder().label(&m.label).xalign(0.0).build();
            let bar = level_bar(left);
            bar.set_size_request(80, -1);
            bar.set_valign(gtk::Align::Center);
            let value = gtk::Label::builder().label(format!("{left} %")).css_classes(["numeric"]).xalign(1.0).build();
            set_level(&value, Level::of(left));
            let reset = gtk::Label::builder().label(m.reset_text(now)).css_classes(["dim-label"]).xalign(0.0).build();
            for (x, w) in [name.upcast_ref::<gtk::Widget>(), bar.upcast_ref(), value.upcast_ref(), reset.upcast_ref()].into_iter().enumerate() {
                grid.attach(w, x as i32, y, 1, 1);
            }
            y += 1;
        }
    }
    grid.upcast()
}

/// Puts the level's style class on `w`, and takes off the others.
fn set_level(w: &impl IsA<gtk::Widget>, level: Level) {
    for l in [Level::Low, Level::Critical] {
        if let Some(c) = l.class() {
            w.remove_css_class(c);
        }
    }
    if let Some(c) = level.class() {
        w.add_css_class(c);
    }
}

/// An extension object: it keeps the shared usage alive while it exists.
macro_rules! extension {
    ($name:ident, $imp:ident, $type_name:literal) => {
        mod $imp {
            use super::*;

            #[derive(Default)]
            pub struct $name {
                pub(super) usage: RefCell<Option<Rc<Usage>>>,
            }

            #[glib::object_subclass]
            impl ObjectSubclass for $name {
                const NAME: &'static str = $type_name;
                type Type = super::$name;
            }

            impl ObjectImpl for $name {
                fn constructed(&self) {
                    self.parent_constructed();
                    self.usage.replace(Some(Usage::get()));
                }

                fn dispose(&self) {
                    self.usage.take();
                }
            }
        }

        glib::wrapper! {
            pub struct $name(ObjectSubclass<$imp::$name>);
        }

        impl $name {
            fn usage(&self) -> Option<Rc<Usage>> {
                self.imp().usage.borrow().clone()
            }
        }
    };
}

extension!(UsageWing, wing_imp, "NirikaraAiUsageWing");
extension!(UsagePage, page_imp, "NirikaraAiUsagePage");
extension!(UsageKnobs, knobs_imp, "NirikaraAiUsageKnobs");

impl Extension for UsageWing {
    fn create(&self) -> gtk::Widget {
        let image = gtk::Image::from_gicon(&icon());
        let label = gtk::Label::builder().css_classes(["numeric"]).build();
        let content = gtk::Box::builder().spacing(4).build();
        content.append(&image);
        content.append(&label);
        let button = gtk::Button::builder().child(&content).css_classes(["flat"]).visible(false).build();
        button.update_property(&[gtk::accessible::Property::Label("AI Usage")]);
        button.connect_clicked(|_| toggle_page());
        if let Some(usage) = self.usage() {
            let (b, l) = (button.downgrade(), label.downgrade());
            usage.watch(move |s| {
                let (Some(button), Some(label)) = (b.upgrade(), l.upgrade()) else { return };
                let (visible, text, level) = match s {
                    State::Loading | State::NotSetUp => (false, None, Level::Ok),
                    State::Failed(_) => (true, None, Level::Ok),
                    State::Ready { report, .. } => match report.tightest() {
                        Some((_, m)) => (true, Some(format!("{} %", m.left())), Level::of(m.left())),
                        None => (!report.entries.is_empty(), None, Level::Ok),
                    },
                };
                button.set_visible(visible);
                label.set_visible(text.is_some());
                label.set_label(text.as_deref().unwrap_or_default());
                set_level(&button, level);
            });
            button.set_has_tooltip(true);
            let u = Rc::downgrade(&usage);
            button.connect_query_tooltip(move |_, _, _, _, tip| {
                match u.upgrade().map(|u| u.state()) {
                    Some(State::Ready { report, .. }) => tip.set_custom(Some(&preview(&report))),
                    Some(State::Failed(e)) => tip.set_text(Some(&e)),
                    _ => return false,
                }
                true
            });
        }
        button.upcast()
    }
}

/// libadwaita draws every level bar in the accent color: our bars take the
/// level's color instead. Added once.
fn add_style() {
    thread_local! {
        static ADDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let Some(display) = gtk::gdk::Display::default() else { return };
    if ADDED.replace(true) {
        return;
    }
    let css = gtk::CssProvider::new();
    css.load_from_string(
        "levelbar.warning > trough > block:not(.empty) { background-color: var(--warning-bg-color); }\n\
         levelbar.error > trough > block:not(.empty) { background-color: var(--error-bg-color); }",
    );
    gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

/// A bar of what is left, like a battery: orange, then red, when low.
fn level_bar(left: u16) -> gtk::LevelBar {
    let bar = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).value(f64::from(left) / 100.0).build();
    // No color from GTK's offsets (green when nearly full): our own, below.
    for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(name));
    }
    add_style();
    if let Some(c) = Level::of(left).class() {
        bar.add_css_class(c);
    }
    bar
}

/// A limit: its name and share left, a bar, and when it resets.
fn limit_row(m: &report::Metric, now: i64) -> gtk::ListBoxRow {
    let left = m.left();
    let name = gtk::Label::builder().label(&m.label).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let value = gtk::Label::builder().label(left_text(left)).css_classes(["numeric", "dim-label"]).build();
    let line = gtk::Box::builder().spacing(8).build();
    line.append(&name);
    line.append(&value);
    let bar = level_bar(left);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&line);
    content.append(&bar);
    let reset = m.reset_text(now);
    if !reset.is_empty() {
        content.append(&gtk::Label::builder().label(reset).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    }
    if Level::of(left) != Level::Ok {
        value.remove_css_class("dim-label");
        set_level(&value, Level::of(left));
    }
    gtk::ListBoxRow::builder().child(&content).activatable(false).build()
}

/// A provider: its name and plan, then one row per limit, or its error.
fn provider_group(p: &report::Provider, now: i64) -> gtk::Box {
    let title = gtk::Label::builder().label(p.title()).css_classes(["heading"]).xalign(0.0).hexpand(true).build();
    let mut notes: Vec<&str> = p.plan.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
    if p.stale {
        notes.push("Not up to date");
    }
    let note = gtk::Label::builder().label(notes.join(" · ")).css_classes(["caption", "dim-label"]).build();
    let head = gtk::Box::builder().spacing(8).margin_start(4).margin_end(4).build();
    head.append(&title);
    head.append(&note);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let limits = p.limits();
    match &p.error {
        Some(e) => {
            // Two lines at most: some errors are long. The tooltip has all of it.
            let row = adw::ActionRow::builder().title("Not Available").subtitle(e).subtitle_lines(2).tooltip_text(e).activatable(false).build();
            row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
            list.append(&row);
        }
        None if limits.is_empty() => list.append(&adw::ActionRow::builder().title("No Limits").activatable(false).build()),
        None => limits.iter().for_each(|m| list.append(&limit_row(m, now))),
    }
    let group = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    group.append(&head);
    group.append(&list);
    group
}

/// A short message in place of the list.
fn message(icon: &str, title: &str, text: &str) -> gtk::Box {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(12).margin_bottom(12).build();
    b.append(&gtk::Image::builder().icon_name(icon).pixel_size(32).css_classes(["dim-label"]).build());
    b.append(&gtk::Label::builder().label(title).css_classes(["heading"]).build());
    b.append(&gtk::Label::builder().label(text).css_classes(["dim-label"]).wrap(true).max_width_chars(36).justify(gtk::Justification::Center).build());
    b
}

/// ai-usagebar's config file, with `~` for the home folder.
fn config_display() -> String {
    let Some(path) = service::config_path() else { return "ai-usagebar's config file".into() };
    match path.strip_prefix(glib::home_dir()) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The page's parts that change.
#[derive(Clone)]
struct PageParts {
    /// The providers, in a scrolled box.
    content: gtk::Box,
    scroll: gtk::ScrolledWindow,
    /// A message in place of the providers. Out of the scrolled box, so its
    /// text wraps to its full height.
    status: gtk::Box,
    updated: gtk::Label,
}

/// Fills the page for `state`.
fn render(parts: &PageParts, state: &State) {
    let PageParts { content, scroll, status, updated } = parts;
    scroll.set_visible(matches!(state, State::Ready { .. }));
    for b in [content, status] {
        while let Some(child) = b.first_child() {
            b.remove(&child);
        }
    }
    updated.set_visible(false);
    match state {
        State::Loading => status.append(&message("content-loading-symbolic", "Loading", "Asking each provider…")),
        State::NotSetUp => status.append(&message(
            "preferences-system-symbolic",
            "Not Set Up",
            &format!("Create {} to pick your providers. The plugin's page in Settings can create it.", config_display()),
        )),
        State::Failed(e) => status.append(&message("dialog-warning-symbolic", "No Usage", e)),
        State::Ready { report, updated: at } => {
            let now = now();
            report.entries.iter().for_each(|p| content.append(&provider_group(p, now)));
            if let Ok(t) = glib::DateTime::from_unix_local(*at).and_then(|t| t.format("%H:%M")) {
                updated.set_label(&format!("Updated at {t}"));
                updated.set_visible(true);
            }
        }
    }
}

impl Extension for UsagePage {
    fn create(&self) -> gtk::Widget {
        // Laid out like the KDE Connect page: a title with a button, then the lists.
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .width_request(340)
            .build();

        let head = gtk::Box::builder().spacing(6).build();
        let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        titles.append(&gtk::Label::builder().label("AI Usage").css_classes(["title-4"]).xalign(0.0).build());
        let updated = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).visible(false).build();
        titles.append(&updated);
        head.append(&titles);
        let settings = gtk::Button::builder()
            .icon_name("preferences-system-symbolic")
            .tooltip_text("Settings")
            .css_classes(["round"])
            .valign(gtk::Align::Center)
            .build();
        settings.connect_clicked(|_| {
            toggle_page();
            if is_gallery() {
                return eprintln!("aiusage: open settings (gallery: not opened)");
            }
            nirikara_plugin::launch::settings(Some(PAGE));
        });
        head.append(&settings);
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Refresh")
            .css_classes(["round"])
            .valign(gtk::Align::Center)
            .build();
        head.append(&refresh);
        root.append(&head);

        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(460)
            .child(&content)
            .build();
        root.append(&scroll);
        let status = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        root.append(&status);
        let parts = PageParts { content, scroll, status, updated };

        if let Some(usage) = self.usage() {
            let u = Rc::downgrade(&usage);
            refresh.connect_clicked(move |_| {
                if let Some(u) = u.upgrade() {
                    u.refresh();
                }
            });
            let p = parts.clone();
            usage.watch(move |s| render(&p, s));
            // Fresh times on each open, and a new fetch (cached when recent).
            let u = Rc::downgrade(&usage);
            root.connect_map(move |_| {
                let Some(u) = u.upgrade() else { return };
                render(&parts, &u.state());
                u.refresh();
            });
        }
        root.upcast()
    }
}

impl Extension for UsageKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("AI Usage").subtitle("Plugin").build();
        let labels: Vec<&str> = gallery::STATES.iter().map(|s| s.1).collect();
        let row = adw::ComboRow::builder().title("State").model(&gtk::StringList::new(&labels)).build();
        let first = gallery::initial();
        row.set_selected(gallery::STATES.iter().position(|s| s.0 == first).unwrap_or(0) as u32);
        let usage = self.usage().map(|u| Rc::downgrade(&u));
        row.connect_selected_notify(move |r| {
            let (Some(u), Some(s)) = (usage.as_ref().and_then(|u| u.upgrade()), gallery::STATES.get(r.selected() as usize)) else { return };
            u.set(gallery::state(s.0));
        });
        section.add_row(&row);
        section.upcast()
    }
}

/// The settings app's page. Not an `extension!`: it must not start the service.
mod prefs_imp {
    use super::*;

    #[derive(Default)]
    pub struct UsagePrefs;

    #[glib::object_subclass]
    impl ObjectSubclass for UsagePrefs {
        const NAME: &'static str = "NirikaraAiUsagePrefs";
        type Type = super::UsagePrefs;
    }

    impl ObjectImpl for UsagePrefs {}
}

glib::wrapper! {
    pub struct UsagePrefs(ObjectSubclass<prefs_imp::UsagePrefs>);
}

/// What a new config file says. ai-usagebar's own defaults apply to the rest.
const STARTER_CONFIG: &str = "\
# ai-usagebar's settings. The nirikara AI Usage plugin reads this file,
# like ai-usagebar's own tools do.
#
# Turn on the providers you use, and off the others. These four are on when
# not set. The others (copilot, cursor, mistral, deepseek, modelstudio…) are off.
[anthropic]
enabled = true

[openai]
enabled = true

[zai]
enabled = false

[openrouter]
enabled = false

# Every provider and option, with its default:
# https://github.com/akitaonrails/ai-usagebar/blob/main/config.example.toml
";

/// Opens the config file in the default text editor. Creates it first when missing.
fn open_config() {
    let Some(path) = service::config_path() else { return };
    if is_gallery() {
        return eprintln!("aiusage: open {} (gallery: not opened)", path.display());
    }
    if !path.exists() {
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&path, STARTER_CONFIG));
        if let Err(e) = made {
            return eprintln!("aiusage: cannot create {}: {e}", path.display());
        }
    }
    match gio::AppInfo::default_for_type("text/plain", false) {
        Some(app) => nirikara_plugin::launch::files(&app, &[gio::File::for_path(&path)]),
        None => eprintln!("aiusage: no app opens text files"),
    }
}

/// The refresh periods ai-usagebar allows, in minutes.
const PERIODS: [u64; 6] = ai_usagebar::config::TRAY_REFRESH_MINUTES;

fn period_text(minutes: u64) -> String {
    match minutes {
        1 => "1 minute".into(),
        60 => "1 hour".into(),
        m => format!("{m} minutes"),
    }
}

/// Saves the refresh period in ai-usagebar's file. The shell sees the file
/// change and uses the new period at once.
fn set_period(minutes: u64) {
    let Some(path) = service::config_path() else { return };
    if is_gallery() {
        return eprintln!("aiusage: refresh every {minutes} min (gallery: not saved)");
    }
    if let Err(e) = ai_usagebar::config::set_tray_value(&path, "refresh_minutes", Some((minutes as i64).into())) {
        eprintln!("aiusage: cannot save the refresh period: {}", e.user_message());
    }
}

impl Extension for UsagePrefs {
    fn create(&self) -> gtk::Widget {
        // Its settings live in ai-usagebar's file: the group says so.
        let group = adw::PreferencesGroup::builder().title("Options").build();
        let providers = adw::ActionRow::builder().title("Providers").subtitle("Turned on or off in the file").build();
        let button = gtk::Button::builder().valign(gtk::Align::Center).build();
        providers.add_suffix(&button);
        let labels: Vec<String> = PERIODS.iter().map(|&m| period_text(m)).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let period = adw::ComboRow::builder().title("Refresh Every").model(&gtk::StringList::new(&labels)).build();
        group.add(&providers);
        group.add(&period);
        let update = {
            let (group, button, period) = (group.downgrade(), button.downgrade(), period.downgrade());
            move || {
                let (Some(group), Some(button), Some(period)) = (group.upgrade(), button.upgrade(), period.upgrade()) else { return };
                let exists = service::config_path().is_some_and(|p| p.exists());
                group.set_description(Some(&match exists {
                    true => format!("Saved in ai-usagebar's file, {}, which its own tools read too.", config_display()),
                    false => "Nothing is shown until ai-usagebar's file exists.".into(),
                }));
                button.set_label(if exists { "Open" } else { "Create" });
                period.set_sensitive(exists);
                let minutes = ai_usagebar::config::Config::load().map_or(5, |c| c.tray.refresh_minutes());
                period.set_selected(PERIODS.iter().position(|&m| m == minutes).unwrap_or(1) as u32);
            }
        };
        update();
        // Connected after the first update: showing the saved value must not save it.
        period.connect_selected_notify(|r| {
            if let Some(&m) = PERIODS.get(r.selected() as usize) {
                set_period(m);
            }
        });
        button.connect_clicked(move |_| {
            open_config();
            update();
        });
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<UsageWing>(module, Point::RightWingItem);
        implement::<UsagePage>(module, Point::IslandPage);
        implement::<UsagePrefs>(module, Point::Prefs);
        implement::<UsageKnobs>(module, Point::GalleryKnobs);
    }
}
