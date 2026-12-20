//! A nirikara plugin: an island icon with the number of pending updates. Hidden
//! when the system is up to date. The updates come from a list of sources (pacman,
//! the AUR, Flatpak, firmware from fwupd, or the user's own): each one has a check
//! command, which prints one line per update, and an update command. A click opens an island page with
//! each source's count. It runs the update commands, of one source or of all
//! sources with updates, in the default terminal (xdg-terminal-exec).
//! Built as `libupdates.so`; install it next to `updates.plugin` (see the plugin docs in website/).
//! In the gallery it runs nothing: a knob sets the count.

use gtk::glib::{self, subclass::prelude::*};
use gtk::{gio, prelude::*};
use adw::prelude::*;
use nirikara_plugin::{Extension, Point, implement, is_gallery, launch, options, toml};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

/// How often to check, in seconds.
const EVERY: u32 = 3600;
/// The gallery's starting count.
const GALLERY_COUNT: u32 = 3;
/// The plugin's module name, for its options.
const MODULE: &str = "updates";
/// The option that holds the sources.
const KEY: &str = "sources";
/// The app action that opens and closes the island page.
const PAGE: &str = "plugin.updates";
/// The app action that checks now. The update script runs it when it ends.
const CHECK: &str = "plugin.updates-check";

/// Where updates come from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub name: String,
    /// Prints one line per pending update.
    check: String,
    /// Installs them. It runs in a terminal, so it may ask for a password.
    update: String,
}

/// What the last check of a source found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// One per pending update, as the check command printed them.
    pub lines: Vec<String>,
    /// The last check failed (no network…): `lines` are from the check before.
    pub failed: bool,
}

impl Found {
    fn count(&self) -> u32 {
        self.lines.len() as u32
    }
}

/// A known tool, offered only when `program` is installed.
struct Preset {
    name: &'static str,
    program: &'static str,
    check: &'static str,
    update: &'static str,
}

/// `fwupdmgr get-updates` prints a block per device, so this reads its JSON and
/// prints one line per device: "Name 1.2.2 -> 1.2.4". The device keys have 6
/// spaces before them, the release keys 10. When the daemon fails, it prints an
/// error object: its message goes to stderr, so the check counts as failed.
const FWUPD_CHECK: &str = r#"fwupdmgr get-updates --json | awk -F'"' '/^      "Name"/ { n = $4; v = "" } /^      "Version"/ { v = $4 } /^          "Version"/ && n { print n " " v " -> " $4; n = "" } /^    "Message"/ { print $4 > "/dev/stderr"; exit 1 }'"#;

const PRESETS: [Preset; 5] = [
    Preset { name: "pacman", program: "checkupdates", check: "checkupdates", update: "sudo pacman -Syu" },
    Preset { name: "AUR (paru)", program: "paru", check: "paru -Qua", update: "paru -Sua" },
    Preset { name: "AUR (yay)", program: "yay", check: "yay -Qua", update: "yay -Sua" },
    Preset { name: "Flatpak", program: "flatpak", check: "flatpak remote-ls --updates --columns=application", update: "flatpak update" },
    Preset { name: "Firmware", program: "fwupdmgr", check: FWUPD_CHECK, update: "fwupdmgr update" },
];

impl Preset {
    /// In the gallery every preset is installed, so its story is the same on every machine.
    fn installed(&self) -> bool {
        is_gallery() || glib::find_program_in_path(self.program).is_some()
    }

    fn source(&self) -> Source {
        Source { name: self.name.into(), check: self.check.into(), update: self.update.into() }
    }
}

/// The "sources" option. When it is not set: every installed preset, with one AUR helper only.
fn sources() -> Vec<Source> {
    if let Some(list) = options::value(MODULE, KEY).and_then(|v| v.try_into().ok()) {
        return list;
    }
    let paru = PRESETS[1].installed();
    PRESETS.iter().filter(|p| p.installed() && !(paru && p.program == "yay")).map(Preset::source).collect()
}

fn save(sources: &[Source]) {
    match toml::Value::try_from(sources) {
        Ok(v) => options::set(MODULE, KEY, v),
        Err(e) => eprintln!("nirikara updates: cannot save the sources: {e}"),
    }
}

/// "12 updates: 9 from pacman, 3 from Flatpak"
fn summary(counts: &[(Source, Found)]) -> String {
    let total: u32 = counts.iter().map(|c| c.1.count()).sum();
    let parts: Vec<String> = counts.iter().filter(|c| c.1.count() > 0).map(|(s, f)| format!("{} from {}", f.count(), s.name)).collect();
    format!("{}: {}", updates(total), parts.join(", "))
}

/// "1 update", "3 updates", or "Up to date".
fn updates(n: u32) -> String {
    match n {
        0 => "Up to date".into(),
        1 => "1 update".into(),
        n => format!("{n} updates"),
    }
}

/// The gallery's fake counts: `n` from pacman, 2 from the AUR when `n` is not 0,
/// a Flatpak check that failed, and 1 firmware update when `n` is not 0.
fn fake(n: u32) -> Vec<(Source, Found)> {
    let lines = |n: u32, name: &str| (1..=n).map(|i| format!("{name}-{i} 1.{i}-1 -> 1.{}-1", i + 1)).collect();
    vec![
        (PRESETS[0].source(), Found { lines: lines(n, "package"), failed: false }),
        (PRESETS[1].source(), Found { lines: lines(if n > 0 { 2 } else { 0 }, "aur-package"), failed: false }),
        (PRESETS[3].source(), Found { lines: vec![], failed: true }),
        (PRESETS[4].source(), Found { lines: if n > 0 { vec!["Integrated Webcam 1.2.2 -> 1.2.4".into()] } else { vec![] }, failed: false }),
    ]
}

/// Opens or closes the island page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}

thread_local! {
    /// The live icon object, for the gallery's knob.
    static ICON: glib::WeakRef<UpdatesIcon> = glib::WeakRef::new();
}

mod imp {
    use super::*;
    use std::cell::Cell;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::UpdatesIcon)]
    pub struct UpdatesIcon {
        /// Pending updates, from all sources.
        #[property(get, set)]
        pub count: Cell<u32>,
        /// What the count is made of.
        #[property(get, set)]
        pub summary: RefCell<String>,
        /// Each source of the last check, with what it found.
        pub counts: RefCell<Vec<(Source, Found)>>,
        /// Grows with each check: an older check that ends late is dropped.
        pub generation: Cell<u32>,
        /// A check runs.
        pub checking: Cell<bool>,
        /// When the last check ended.
        pub checked: RefCell<Option<glib::DateTime>>,
        /// An automatic check was skipped: the network is metered.
        pub paused: Cell<bool>,
        pub metered: RefCell<Option<glib::SignalHandlerId>>,
        /// The sources of the last check started, even if it has not ended yet.
        pub requested: RefCell<Vec<Source>>,
        pub timer: RefCell<Option<glib::SourceId>>,
        pub monitor: RefCell<Option<gio::FileMonitor>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesIcon {
        const NAME: &'static str = "NirikaraUpdatesIcon";
        type Type = super::UpdatesIcon;
    }

    #[glib::derived_properties]
    impl ObjectImpl for UpdatesIcon {
        /// The plugin turned on: check now, every hour, and when the sources change.
        /// Not on a metered network, like GNOME Software: then once it is not metered.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            ICON.with(|i| i.set(Some(&*obj)));
            if is_gallery() {
                obj.show(fake(GALLERY_COUNT));
                return;
            }
            obj.auto_check();
            let weak = obj.downgrade();
            let id = glib::timeout_add_seconds_local(EVERY, move || {
                if let Some(o) = weak.upgrade() {
                    o.auto_check();
                }
                glib::ControlFlow::Continue
            });
            self.timer.replace(Some(id));
            let action = gio::SimpleAction::new(CHECK, None);
            let weak = obj.downgrade();
            action.connect_activate(move |_, _| {
                if let Some(o) = weak.upgrade() {
                    o.check();
                }
            });
            if let Some(shell) = gio::Application::default() {
                shell.add_action(&action);
            }
            // The whole config file: check only when the sources changed.
            let weak = obj.downgrade();
            self.monitor.replace(options::watch(move || {
                let Some(o) = weak.upgrade() else { return };
                if *o.imp().requested.borrow() != sources() {
                    o.auto_check();
                }
            }));
            let weak = obj.downgrade();
            let id = gio::NetworkMonitor::default().connect_network_metered_notify(move |n| {
                if let Some(o) = weak.upgrade().filter(|o| o.imp().paused.get() && !n.is_network_metered()) {
                    o.check();
                }
            });
            self.metered.replace(Some(id));
        }

        /// The plugin turned off.
        fn dispose(&self) {
            if let Some(id) = self.timer.take() {
                id.remove();
            }
            self.monitor.take();
            if let Some(id) = self.metered.take() {
                gio::NetworkMonitor::default().disconnect(id);
            }
            if let Some(shell) = gio::Application::default() {
                shell.remove_action(CHECK);
            }
        }
    }
}

glib::wrapper! {
    pub struct UpdatesIcon(ObjectSubclass<imp::UpdatesIcon>);
}

impl UpdatesIcon {
    /// Counts first, then the notify: the page redraws from them. It notifies even
    /// when the text did not change, as a source with no updates may have come or gone.
    fn show(&self, counts: Vec<(Source, Found)>) {
        let total = counts.iter().map(|c| c.1.count()).sum::<u32>();
        self.imp().summary.replace(summary(&counts));
        self.imp().counts.replace(counts);
        self.imp().checking.set(false);
        self.imp().checked.replace(glib::DateTime::now_local().ok());
        self.set_count(total);
        self.notify_summary();
    }

    /// Runs the update command of source `only`, or of every source with updates,
    /// in one terminal. When they end, the script asks the shell to check again.
    fn update(&self, only: Option<usize>) {
        if is_gallery() {
            return eprintln!("updates: update {only:?} (gallery: nothing runs)");
        }
        let commands: Vec<String> = self
            .imp()
            .counts
            .borrow()
            .iter()
            .enumerate()
            .filter(|(i, c)| only.map_or(c.1.count() > 0, |o| o == *i) && !c.0.update.trim().is_empty())
            .map(|(_, c)| c.0.update.clone())
            .collect();
        if commands.is_empty() {
            return;
        }
        // The terminal's process cannot tell when it ends: Ghostty or Ptyxis may
        // run every window in one process. So the script calls the shell back.
        let shell = gio::Application::default().and_then(|a| a.application_id()).unwrap_or_else(|| "dev.nirikara.Shell".into());
        launch::command(&["xdg-terminal-exec", "sh", "-c", &script(&commands, &shell)]);
    }

    /// A check that the user did not ask for: skipped on a metered network.
    /// Then a source list that changed still applies at once, with no network:
    /// a removed source must not stay, nor run with Update All.
    fn auto_check(&self) {
        if !gio::NetworkMonitor::default().is_network_metered() {
            return self.check();
        }
        self.imp().paused.set(true);
        let sources = sources();
        if *self.imp().requested.borrow() != sources {
            // A running check has the old list: drop its results.
            self.imp().generation.set(self.imp().generation.get().wrapping_add(1));
            self.imp().requested.replace(sources.clone());
            let counts = reconcile(&self.imp().counts.borrow(), sources);
            // Not a check: keep the time of the last one.
            let checked = self.imp().checked.borrow().clone();
            self.show(counts);
            self.imp().checked.replace(checked);
        }
        self.notify_summary();
    }

    fn check(&self) {
        self.imp().paused.set(false);
        let generation = self.imp().generation.get().wrapping_add(1);
        self.imp().generation.set(generation);
        // The page shows that a check runs.
        self.imp().checking.set(true);
        self.notify_summary();
        let sources = sources();
        self.imp().requested.replace(sources.clone());
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            // Each check starts now, so they run at the same time, then wait in order.
            let checks: Vec<_> = sources
                .into_iter()
                .map(|source| glib::spawn_future_local(async move { (pending(&source.check).await, source) }))
                .collect();
            let mut counts = Vec::new();
            for check in checks {
                if let Ok((found, source)) = check.await {
                    counts.push((source, found));
                }
            }
            if let Some(o) = weak.upgrade().filter(|o| o.imp().generation.get() == generation) {
                let counts = keep_on_failure(&o.imp().counts.borrow(), counts);
                o.show(counts);
            }
        });
    }
}

/// The new source list, each with what the last check found for the same
/// check command. A new source has found nothing yet.
fn reconcile(old: &[(Source, Found)], sources: Vec<Source>) -> Vec<(Source, Found)> {
    sources
        .into_iter()
        .map(|s| {
            let found = old.iter().find(|o| o.0.check == s.check).map(|o| o.1.clone()).unwrap_or_default();
            (s, found)
        })
        .collect()
}

/// The update script: `;`, not `&&`, so a failing source does not stop the
/// others. Then the shell checks again, and the terminal stays open.
fn script(commands: &[String], shell: &str) -> String {
    format!("{}; gapplication action {shell} {CHECK}; read -rp 'Done. Press Enter to close.'", commands.join("; "))
}

/// A failed check keeps what the check before found for the same source.
fn keep_on_failure(old: &[(Source, Found)], new: Vec<(Source, Option<Vec<String>>)>) -> Vec<(Source, Found)> {
    new.into_iter()
        .map(|(source, lines)| {
            let found = match lines {
                Some(lines) => Found { lines, failed: false },
                None => {
                    let before = old.iter().find(|o| o.0.check == source.check).map(|o| o.1.lines.clone());
                    Found { lines: before.unwrap_or_default(), failed: true }
                }
            };
            (source, found)
        })
        .collect()
}

/// The lines `check` prints, one per update. `None` when it failed.
/// Tools disagree on exit codes: `checkupdates` exits with 2 when there is
/// nothing, `paru -Qua` with 1. So a check failed only when it exits with an
/// error, prints nothing, and writes to stderr (`checkupdates` with no network).
async fn pending(check: &str) -> Option<Vec<String>> {
    if check.trim().is_empty() {
        return Some(vec![]);
    }
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE;
    let proc = gio::Subprocess::newv(&["sh".as_ref(), "-c".as_ref(), check.as_ref()], flags).ok()?;
    let (out, err) = proc.communicate_utf8_future(None).await.ok()?;
    let lines: Vec<String> = out.unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    let failed = proc.exit_status() != 0 && lines.is_empty() && err.is_some_and(|e| !e.trim().is_empty());
    (!failed).then_some(lines)
}

impl Extension for UpdatesIcon {
    fn create(&self) -> gtk::Widget {
        let icon = gtk::Image::from_icon_name("software-update-available-symbolic");
        let label = gtk::Label::new(None);
        let row = gtk::Box::builder().spacing(4).build();
        row.append(&icon);
        row.append(&label);
        self.bind_property("count", &label, "label").sync_create().build();
        self.bind_property("count", &row, "visible").transform_to(|_, n: u32| Some(n > 0)).sync_create().build();
        // A click opens the island page: the shell handles it.
        self.bind_property("summary", &row, "tooltip-text").sync_create().build();
        row.upcast()
    }
}

mod knobs_imp {
    use super::*;

    #[derive(Default)]
    pub struct UpdatesKnobs;

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesKnobs {
        const NAME: &'static str = "NirikaraUpdatesKnobs";
        type Type = super::UpdatesKnobs;
    }

    impl ObjectImpl for UpdatesKnobs {}
}

glib::wrapper! {
    /// Gallery only: sets the fake count.
    pub struct UpdatesKnobs(ObjectSubclass<knobs_imp::UpdatesKnobs>);
}

impl Extension for UpdatesKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("System Updates").subtitle("Plugin").build();
        let count = adw::SpinRow::with_range(0.0, 500.0, 1.0);
        count.set_title("Pending Updates");
        count.set_value(GALLERY_COUNT.into());
        count.connect_value_notify(|r| {
            if let Some(icon) = ICON.with(|i| i.upgrade()) {
                icon.show(fake(r.value() as u32));
            }
        });
        section.add_row(&count);
        let metered = adw::SwitchRow::builder().title("Metered Network").build();
        metered.connect_active_notify(|r| {
            if let Some(icon) = ICON.with(|i| i.upgrade()) {
                icon.imp().paused.set(r.is_active());
                icon.notify_summary();
            }
        });
        section.add_row(&metered);
        section.upcast()
    }
}

mod prefs_imp {
    use super::*;

    #[derive(Default)]
    pub struct UpdatesPrefs;

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesPrefs {
        const NAME: &'static str = "NirikaraUpdatesPrefs";
        type Type = super::UpdatesPrefs;
    }

    impl ObjectImpl for UpdatesPrefs {}
}

glib::wrapper! {
    /// The plugin's settings: the list of sources.
    pub struct UpdatesPrefs(ObjectSubclass<prefs_imp::UpdatesPrefs>);
}

/// The list being edited, shared by the rows and the add menu.
type Sources = Rc<RefCell<Vec<Source>>>;

/// Rebuilds the rows, and the add menu: the installed presets that are not in the
/// list yet, then a custom source. `open` is the row to expand.
fn fill(list: &gtk::ListBox, menu: &gio::Menu, sources: &Sources, open: Option<usize>) {
    list.remove_all();
    let current = sources.borrow().clone();
    for (i, s) in current.iter().enumerate() {
        // The command is plain text, not markup ("&&" in it is fine), and long ones
        // end with "…": the full command is in the "Check Command" field.
        let row = adw::ExpanderRow::builder()
            .title(&s.name)
            .subtitle(&s.check)
            .use_markup(false)
            .subtitle_lines(1)
            .expanded(open == Some(i))
            .build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Remove")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove")]);
        let (l, m, all) = (list.clone(), menu.clone(), sources.clone());
        remove.connect_clicked(move |_| {
            all.borrow_mut().remove(i);
            save(&all.borrow());
            fill(&l, &m, &all, None);
        });
        row.add_suffix(&remove);
        let fields: [(&str, fn(&mut Source) -> &mut String); 3] = [
            ("Name", |s| &mut s.name),
            ("Check Command", |s| &mut s.check),
            ("Update Command", |s| &mut s.update),
        ];
        for (title, field) in fields {
            let entry = adw::EntryRow::builder().title(title).show_apply_button(true).build();
            entry.set_text(field(&mut s.clone()));
            let (all, expander) = (sources.clone(), row.clone());
            // Saved on Enter or the apply button, not on each key.
            entry.connect_apply(move |e| {
                let mut list = all.borrow_mut();
                *field(&mut list[i]) = e.text().trim().to_string();
                expander.set_title(&list[i].name);
                expander.set_subtitle(&list[i].check);
                save(&list);
            });
            row.add_row(&entry);
        }
        list.append(&row);
    }
    menu.remove_all();
    let presets = gio::Menu::new();
    for p in PRESETS.iter().filter(|p| p.installed() && !sources.borrow().iter().any(|s| s.check == p.check)) {
        presets.append(Some(p.name), Some(&format!("updates.add('{}')", p.name)));
    }
    menu.append_section(None, &presets);
    let custom = gio::Menu::new();
    custom.append(Some("Custom Source"), Some("updates.add('')"));
    menu.append_section(None, &custom);
}

impl Extension for UpdatesPrefs {
    fn create(&self) -> gtk::Widget {
        let sources: Sources = Rc::new(RefCell::new(sources()));
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let empty = gtk::Label::builder().label("No sources: the icon never shows").css_classes(["dim-label"]).margin_top(12).margin_bottom(12).build();
        list.set_placeholder(Some(&empty));
        let menu = gio::Menu::new();
        let add = gtk::MenuButton::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text("Add a Source")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .menu_model(&menu)
            .build();
        add.update_property(&[gtk::accessible::Property::Label("Add a Source")]);
        let action = gio::SimpleAction::new("add", Some(glib::VariantTy::STRING));
        let (l, m, all) = (list.clone(), menu.clone(), sources.clone());
        action.connect_activate(move |_, name| {
            let name = name.and_then(|n| n.str()).unwrap_or_default();
            let source = PRESETS.iter().find(|p| p.name == name).map_or_else(|| Source { name: "Custom".into(), ..Default::default() }, Preset::source);
            all.borrow_mut().push(source);
            save(&all.borrow());
            let last = all.borrow().len() - 1;
            fill(&l, &m, &all, Some(last));
        });
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        fill(&list, &menu, &sources, None);
        let group = adw::PreferencesGroup::builder()
            .title("Update Sources")
            .description("A check command prints one line per update. The update command runs in your default terminal.")
            .header_suffix(&add)
            .build();
        group.insert_action_group("updates", Some(&actions));
        group.add(&list);
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page.upcast()
    }
}

mod page_imp {
    use super::*;

    #[derive(Default)]
    pub struct UpdatesPage;

    #[glib::object_subclass]
    impl ObjectSubclass for UpdatesPage {
        const NAME: &'static str = "NirikaraUpdatesPage";
        type Type = super::UpdatesPage;
    }

    impl ObjectImpl for UpdatesPage {}
}

glib::wrapper! {
    /// The island page: each source with its count, and buttons to update.
    pub struct UpdatesPage(ObjectSubclass<page_imp::UpdatesPage>);
}

/// Runs an update from the page, then closes it.
fn run(only: Option<usize>) {
    toggle_page();
    if let Some(icon) = ICON.with(|i| i.upgrade()) {
        icon.update(only);
    }
}

/// Rebuilds the page from the icon's last check.
fn fill_page(icon: &UpdatesIcon, state: &gtk::Label, refresh: &gtk::Button, list: &gtk::ListBox, all: &gtk::Button) {
    let checking = icon.imp().checking.get();
    let time = icon.imp().checked.borrow().as_ref().and_then(|t| t.format("%H:%M").ok());
    let mut text = match (checking, time) {
        (true, _) => "Checking…".to_string(),
        (false, Some(t)) => format!("{}, checked at {t}", updates(icon.count())),
        (false, None) => "Not checked yet".to_string(),
    };
    if icon.imp().paused.get() {
        text.push_str(". Paused on a metered network");
    }
    state.set_label(&text);
    refresh.set_sensitive(!checking);
    all.set_sensitive(icon.count() > 0);
    list.remove_all();
    for (i, (source, found)) in icon.imp().counts.borrow().iter().enumerate() {
        let n = found.count();
        let subtitle = match (found.failed, n) {
            (true, 0) => "Check failed".to_string(),
            (true, n) => format!("{}, check failed", updates(n)),
            (false, n) => updates(n),
        };
        if n == 0 {
            list.append(&adw::ActionRow::builder().title(&source.name).subtitle(subtitle).build());
            continue;
        }
        // A source with updates opens to list them, as its check printed them.
        // The gallery shows the first list open, for its story.
        let row = adw::ExpanderRow::builder().title(&source.name).subtitle(subtitle).expanded(is_gallery() && i == 0).build();
        let button = gtk::Button::builder().label("Update").valign(gtk::Align::Center).build();
        button.connect_clicked(move |_| run(Some(i)));
        row.add_suffix(&button);
        let packages = gtk::Label::builder()
            .label(found.lines.join("\n"))
            .xalign(0.0)
            .selectable(true)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .css_classes(["caption", "monospace"])
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        // A long list scrolls, so the page stays on screen.
        let scroll = gtk::ScrolledWindow::builder()
            .child(&packages)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(200)
            .build();
        row.add_row(&scroll);
        list.append(&row);
    }
}

impl Extension for UpdatesPage {
    fn create(&self) -> gtk::Widget {
        // Laid out like the KDE Connect page: a title with a link to the settings,
        // the list, then the main action.
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .width_request(340)
            .build();
        let head = gtk::Box::builder().spacing(6).build();
        let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        titles.append(&gtk::Label::builder().label("System Updates").css_classes(["title-4"]).xalign(0.0).build());
        let state = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).wrap(true).build();
        titles.append(&state);
        head.append(&titles);
        let refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Check Now")
            .css_classes(["round"])
            .valign(gtk::Align::Center)
            .build();
        refresh.update_property(&[gtk::accessible::Property::Label("Check Now")]);
        refresh.connect_clicked(|_| match ICON.with(|i| i.upgrade()) {
            Some(icon) if !is_gallery() => icon.check(),
            _ => eprintln!("updates: check now (gallery: nothing runs)"),
        });
        head.append(&refresh);
        let settings = gtk::Button::builder()
            .icon_name("emblem-system-symbolic")
            .tooltip_text("Update Sources")
            .css_classes(["round"])
            .valign(gtk::Align::Center)
            .build();
        settings.update_property(&[gtk::accessible::Property::Label("Update Sources")]);
        settings.connect_clicked(|_| {
            toggle_page();
            if !is_gallery() {
                launch::settings(Some(PAGE));
            }
        });
        head.append(&settings);
        root.append(&head);

        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let empty = gtk::Label::builder().label("No update sources").css_classes(["dim-label"]).margin_top(12).margin_bottom(12).build();
        list.set_placeholder(Some(&empty));
        root.append(&list);

        let all = gtk::Button::builder().label("Update All").halign(gtk::Align::Center).css_classes(["pill", "suggested-action"]).build();
        all.connect_clicked(|_| run(None));
        root.append(&all);

        // The icon object holds the counts: the shell creates every object before any widget.
        if let Some(icon) = ICON.with(|i| i.upgrade()) {
            fill_page(&icon, &state, &refresh, &list, &all);
            let (state, refresh, list, all) = (state.downgrade(), refresh.downgrade(), list.downgrade(), all.downgrade());
            icon.connect_summary_notify(move |icon| {
                if let (Some(s), Some(r), Some(l), Some(a)) = (state.upgrade(), refresh.upgrade(), list.upgrade(), all.upgrade()) {
                    fill_page(icon, &s, &r, &l, &a);
                }
            });
        }
        root.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<UpdatesIcon>(module, Point::StatusIcon);
        implement::<UpdatesPage>(module, Point::IslandPage);
        implement::<UpdatesPrefs>(module, Point::Prefs);
        implement::<UpdatesKnobs>(module, Point::GalleryKnobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_names_each_source_with_updates() {
        let found = |n: usize| Found { lines: vec!["x".into(); n], failed: false };
        let counts = vec![(PRESETS[0].source(), found(9)), (PRESETS[1].source(), found(0)), (PRESETS[3].source(), found(3))];
        assert_eq!(summary(&counts), "12 updates: 9 from pacman, 3 from Flatpak");
        assert_eq!(updates(0), "Up to date");
        assert_eq!(updates(1), "1 update");
    }

    #[test]
    fn a_failed_check_keeps_the_lines_from_before() {
        let (pacman, flatpak) = (PRESETS[0].source(), PRESETS[3].source());
        let old = vec![(pacman.clone(), Found { lines: vec!["linux".into()], failed: false })];
        let new = keep_on_failure(&old, vec![(pacman, None), (flatpak, Some(vec!["app".into()]))]);
        assert_eq!(new[0].1, Found { lines: vec!["linux".into()], failed: true });
        assert_eq!(new[1].1, Found { lines: vec!["app".into()], failed: false });
    }

    #[test]
    fn the_script_runs_every_command_then_asks_for_a_check() {
        let script = script(&["sudo pacman -Syu".into(), "flatpak update".into()], "dev.nirikara.Shell");
        assert_eq!(
            script,
            "sudo pacman -Syu; flatpak update; gapplication action dev.nirikara.Shell plugin.updates-check; read -rp 'Done. Press Enter to close.'"
        );
    }

    #[test]
    fn a_new_source_list_keeps_what_was_found_for_the_sources_that_stay() {
        let (pacman, paru, flatpak) = (PRESETS[0].source(), PRESETS[1].source(), PRESETS[3].source());
        let found = Found { lines: vec!["linux".into()], failed: false };
        let old = vec![(pacman.clone(), found.clone()), (paru, found.clone())];
        let new = reconcile(&old, vec![pacman.clone(), flatpak.clone()]);
        assert_eq!(new, vec![(pacman, found), (flatpak, Found::default())]);
    }

    #[test]
    fn sources_survive_a_round_trip_through_toml() {
        let list = vec![PRESETS[0].source(), Source { name: "Mine".into(), ..Default::default() }];
        let value = toml::Value::try_from(&list).unwrap();
        assert_eq!(value.try_into::<Vec<Source>>().unwrap(), list);
    }

    /// Runs the fwupd check on `json`, as if `fwupdmgr` had printed it.
    fn fwupd(json: &str) -> (String, String, bool) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let check = FWUPD_CHECK.replace("fwupdmgr get-updates --json", "cat");
        let mut child = Command::new("sh").args(["-c", &check]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(json.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap(), out.status.success())
    }

    #[test]
    fn the_fwupd_check_prints_one_line_per_device() {
        // Cut from the real output of fwupd 2.1.10.
        let json = r#"{
  "Devices": [
    {
      "Name": "Integrated Webcam™",
      "DeviceId": "08d460be0f1f9f128413f816022a6439e0078018",
      "Summary": "Fake webcam",
      "Version": "1.2.2",
      "VersionLowest": "1.2.0",
      "Releases": [
        {
          "Name": "Integrated Webcam",
          "Summary": "Firmware for the fake webcam",
          "Version": "1.2.4",
          "Checksum": [
            "0000000000000000000000000000000000000000"
          ]
        },
        {
          "Name": "Integrated Webcam",
          "Version": "1.2.3"
        }
      ]
    },
    {
      "Name": "System Firmware",
      "Version": "0.0.3.17",
      "Releases": [
        {
          "Name": "Laptop System Update",
          "Version": "0.0.3.19"
        }
      ]
    }
  ]
}"#;
        assert_eq!(fwupd(json), ("Integrated Webcam™ 1.2.2 -> 1.2.4\nSystem Firmware 0.0.3.17 -> 0.0.3.19\n".into(), String::new(), true));
        assert_eq!(fwupd("{\n  \"Devices\": [\n  ]\n}\n"), (String::new(), String::new(), true));
    }

    #[test]
    fn the_fwupd_check_fails_when_the_daemon_does() {
        let json = r#"{
  "Error": {
    "Domain": "g-dbus-error-quark",
    "Code": 23,
    "Message": "Failed to connect to daemon"
  }
}"#;
        assert_eq!(fwupd(json), (String::new(), "Failed to connect to daemon\n".into(), false));
    }
}
