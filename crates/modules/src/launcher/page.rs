//! App launcher: type to filter, Enter or click to start, arrows to move.
//! Below the apps come the open windows, the shell's own pages and actions,
//! then search providers add results from other apps.

use super::providers::{self, Meta, Provider};
use crate::dock::Finder;
use gtk::gio;
use gtk::prelude::*;
use nirikara_core::module::{Ctx, Entry};
use nirikara_core::niri::{Niri, NiriAction, Win};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

const MAX_RESULTS: usize = 30;
/// Shell pages and actions shown at most.
const MAX_SHELL: usize = 5;

pub struct Launcher {
    pub root: gtk::Box,
    entry: gtk::SearchEntry,
    list: gtk::ListBox,
    ctx: Ctx,
    niri: Rc<Niri>,
    finder: Rc<Finder>,
    apps: RefCell<Vec<App>>,
    providers: RefCell<Vec<Rc<Provider>>>,
    /// What each row of the list opens, by index.
    shown: RefCell<Vec<Hit>>,
    /// The apps, windows and shell entries come first, then the results of each provider, in order.
    local_count: Cell<usize>,
    group_sizes: RefCell<Vec<usize>>,
    /// Grows on each query: late answers to an old one are dropped.
    query: Cell<u64>,
    terms: RefCell<Vec<String>>,
}

#[derive(Clone)]
enum Hit {
    App(gio::AppInfo),
    /// An open window, by its niri id.
    Window(u64),
    /// A page or action of the shell.
    Shell(Entry),
    /// A provider's result, by its id.
    Result(Rc<Provider>, String),
}

/// An app with its search text lowered once, and its row built on first use.
struct App {
    info: gio::AppInfo,
    name: String,
    exe: String,
    desc: String,
    row: OnceCell<gtk::ListBoxRow>,
}

impl App {
    fn new(info: gio::AppInfo) -> Self {
        Self {
            name: info.display_name().to_lowercase(),
            exe: info.executable().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default(),
            desc: info.description().map(|d| d.to_lowercase()).unwrap_or_default(),
            info,
            row: OnceCell::new(),
        }
    }
}

/// Lower is better; `None` hides the app.
fn score(app: &App, query: &str) -> Option<u8> {
    let name = &app.name;
    if query.is_empty() || name.starts_with(query) {
        return Some(0);
    }
    if name.split_whitespace().any(|w| w.starts_with(query)) {
        return Some(1);
    }
    if name.contains(query) {
        return Some(2);
    }
    (app.exe.contains(query) || app.desc.contains(query)).then_some(3)
}

fn row(icon: Option<gio::Icon>, name: &str, desc: &str) -> gtk::ListBoxRow {
    let icon = match icon {
        Some(i) => gtk::Image::from_gicon(&i),
        None => gtk::Image::from_icon_name("application-x-executable"),
    };
    icon.set_pixel_size(32);
    let name = gtk::Label::builder()
        .label(name)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["heading"])
        .build();
    let desc = gtk::Label::builder()
        .label(desc)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["dim-label", "caption"])
        .build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    texts.append(&name);
    texts.append(&desc);
    let b = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    b.append(&icon);
    b.append(&texts);
    gtk::ListBoxRow::builder().child(&b).build()
}

fn app_row(app: &gio::AppInfo) -> gtk::ListBoxRow {
    row(app.icon(), &app.display_name(), &app.description().unwrap_or_default())
}

/// Lower is better; `None` hides the window. Each term must be in the title or
/// the app name. A title or name that starts with the first term comes first.
/// Shell entries use it too, with their keywords as the app name.
fn window_score(title: &str, app: &str, terms: &[String]) -> Option<u8> {
    let first = terms.first()?;
    if !terms.iter().all(|t| title.contains(t.as_str()) || app.contains(t.as_str())) {
        return None;
    }
    let starts = |s: &str| s.starts_with(first.as_str()) || s.split_whitespace().any(|w| w.starts_with(first.as_str()));
    Some(if starts(title) || starts(app) { 0 } else { 1 })
}

/// The title of a group: an icon and a name.
fn group_header(icon: gtk::Image, name: &str) -> gtk::Widget {
    icon.set_pixel_size(16);
    let name = gtk::Label::builder().label(name).xalign(0.0).css_classes(["heading"]).build();
    let b = gtk::Box::builder().spacing(8).css_classes(["launcher-group"]).build();
    b.append(&icon);
    b.append(&name);
    b.upcast()
}

/// The title of a provider's group: its app's icon and name.
fn provider_header(p: &Provider) -> gtk::Widget {
    let icon = match &p.icon {
        Some(i) => gtk::Image::from_gicon(i),
        None => gtk::Image::from_icon_name("application-x-executable"),
    };
    group_header(icon, &p.name)
}

impl Launcher {
    pub fn new(ctx: &Ctx, niri: Rc<Niri>, finder: Rc<Finder>) -> Rc<Self> {
        let island = ctx.island.clone();
        let entry = gtk::SearchEntry::builder()
            .placeholder_text("Search")
            .search_delay(0)
            .css_classes(["launcher-entry"])
            .build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(420)
            .child(&list)
            .build();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .width_request(480)
            .css_classes(["island-page", "panel"])
            .build();
        root.append(&entry);
        root.append(&scroll);
        let this = Rc::new(Self {
            root,
            entry: entry.clone(),
            list: list.clone(),
            ctx: ctx.clone(),
            niri,
            finder,
            apps: RefCell::default(),
            providers: RefCell::default(),
            shown: RefCell::default(),
            local_count: Cell::new(0),
            group_sizes: RefCell::default(),
            query: Cell::new(0),
            terms: RefCell::default(),
        });

        // A header above the first window, and above the first result of each provider.
        let weak = Rc::downgrade(&this);
        list.set_header_func(move |row, _| {
            let Some(this) = weak.upgrade() else { return };
            let shown = this.shown.borrow();
            let i = row.index() as usize;
            let header = match (shown.get(i), i.checked_sub(1).and_then(|p| shown.get(p))) {
                (Some(Hit::Result(p, _)), Some(Hit::Result(before, _))) if Rc::ptr_eq(p, before) => None,
                (Some(Hit::Result(p, _)), _) => Some(provider_header(p)),
                (Some(Hit::Window(_)), Some(Hit::Window(_))) => None,
                (Some(Hit::Window(_)), _) => Some(group_header(gtk::Image::from_icon_name("focus-windows-symbolic"), "Windows")),
                (Some(Hit::Shell(_)), Some(Hit::Shell(_))) => None,
                (Some(Hit::Shell(_)), _) => Some(group_header(gtk::Image::from_icon_name("emblem-system-symbolic"), "Shell")),
                _ => None,
            };
            row.set_header(header.as_ref());
        });

        let weak = Rc::downgrade(&this);
        entry.connect_search_changed(move |e| {
            if let Some(this) = weak.upgrade() {
                this.search(&e.text());
            }
        });

        let launch = {
            let (weak, island) = (Rc::downgrade(&this), island.clone());
            move |index: i32| {
                let Some(this) = weak.upgrade() else { return };
                let Some(hit) = usize::try_from(index).ok().and_then(|i| this.shown.borrow().get(i).cloned()) else {
                    return;
                };
                // Close first: a shell entry may open another page.
                if let Some(i) = island.upgrade() {
                    i.collapse();
                }
                match hit {
                    Hit::App(app) if nirikara_core::is_fake() => eprintln!("fake mode: {} not launched", app.name()),
                    Hit::App(app) => nirikara_plugin::launch::app(&app),
                    Hit::Window(id) => this.niri.action(NiriAction::FocusWindow { id }),
                    Hit::Shell(e) => (e.run)(&this.ctx),
                    Hit::Result(p, id) => p.activate(&id, &this.terms.borrow()),
                }
            }
        };
        let (l, la) = (list.clone(), launch.clone());
        entry.connect_activate(move |_| la(l.selected_row().map_or(0, |r| r.index())));
        list.connect_row_activated(move |_, r| launch(r.index()));

        nirikara_core::widgets::arrow_keys(&this.entry, &list, &scroll);
        this
    }

    /// Shows the apps and windows that match at once, then each provider's results as they come.
    fn search(self: &Rc<Self>, text: &str) {
        let query = self.query.get() + 1;
        self.query.set(query);
        let lower = text.to_lowercase();
        self.shown.replace(Vec::new());
        self.list.remove_all();
        {
            let apps = self.apps.borrow();
            // `apps` is sorted by name, so a stable sort on score keeps names in order.
            let mut hits: Vec<(u8, &App)> = apps.iter().filter_map(|a| Some((score(a, lower.trim())?, a))).collect();
            hits.sort_by_key(|h| h.0);
            hits.truncate(MAX_RESULTS);
            for (_, app) in hits {
                self.shown.borrow_mut().push(Hit::App(app.info.clone()));
                self.list.append(app.row.get_or_init(|| app_row(&app.info)));
            }
        }
        let terms: Vec<String> = text.split_whitespace().map(String::from).collect();
        self.add_windows(&terms);
        self.add_shell(&terms);
        self.list.select_row(self.list.row_at_index(0).as_ref());
        self.local_count.set(self.shown.borrow().len());

        let providers = self.providers.borrow().clone();
        self.group_sizes.replace(vec![0; providers.len()]);
        self.terms.replace(terms.clone());
        if terms.is_empty() {
            return;
        }
        for (k, p) in providers.into_iter().enumerate() {
            let (weak, terms) = (Rc::downgrade(self), terms.clone());
            nirikara_core::spawn(async move {
                let metas = p.search(&terms).await;
                // Drop the answer when the query has changed since.
                if let Some(this) = weak.upgrade()
                    && this.query.get() == query
                {
                    this.add_group(k, &p, metas);
                }
            });
        }
    }

    /// The open windows whose title or app name has all the terms. None for an empty query.
    fn add_windows(&self, terms: &[String]) {
        let lower: Vec<String> = terms.iter().map(|t| t.to_lowercase()).collect();
        let state = self.niri.state.get();
        let mut hits: Vec<(u8, &Win, Option<gio::AppInfo>, String)> = state
            .windows
            .iter()
            .filter_map(|w| {
                let app_id = w.app_id.as_deref().unwrap_or_default();
                let app = self.finder.find(app_id);
                let name = app.as_ref().map_or_else(|| app_id.to_string(), |a| a.display_name().to_string());
                let title = w.title.as_deref().unwrap_or_default();
                let score = window_score(&title.to_lowercase(), &name.to_lowercase(), &lower)?;
                Some((score, w, app, name))
            })
            .collect();
        hits.sort_by_key(|h| h.0);
        for (_, w, app, name) in hits.into_iter().take(providers::MAX_RESULTS) {
            let title = w.title.as_deref().filter(|t| !t.is_empty()).unwrap_or(&name);
            self.shown.borrow_mut().push(Hit::Window(w.id));
            self.list.append(&row(app.and_then(|a| a.icon()), title, &name));
        }
    }

    /// The shell pages and actions of the running modules that have all the terms in their title or keywords.
    fn add_shell(&self, terms: &[String]) {
        let lower: Vec<String> = terms.iter().map(|t| t.to_lowercase()).collect();
        let reg = self.ctx.shell.registry();
        for (e, desc) in shell_hits(reg.entries(), &lower) {
            let r = row(Some(gio::ThemedIcon::new(e.icon).upcast()), e.title, &desc);
            // The hit first: the header function reads it.
            self.shown.borrow_mut().push(Hit::Shell(e));
            self.list.append(&r);
        }
    }

    /// Puts a provider's results at its place, after the apps, the windows and the providers before it.
    fn add_group(&self, k: usize, p: &Rc<Provider>, metas: Vec<Meta>) {
        let metas: Vec<Meta> = metas.into_iter().take(providers::MAX_RESULTS).collect();
        let at = self.local_count.get() + self.group_sizes.borrow()[..k].iter().sum::<usize>();
        self.group_sizes.borrow_mut()[k] = metas.len();
        for (j, m) in metas.into_iter().enumerate() {
            let r = row(m.icon.or_else(|| p.icon.clone()), &m.name, &m.description);
            // Rows and hits stay in step: the header function reads the hits.
            self.shown.borrow_mut().insert(at + j, Hit::Result(p.clone(), m.id));
            self.list.insert(&r, (at + j) as i32);
        }
        if self.list.selected_row().is_none() {
            self.list.select_row(self.list.row_at_index(0).as_ref());
        }
    }

    /// Fresh apps, fresh providers and an empty query each time the launcher opens.
    pub fn reset(&self) {
        let infos: Vec<gio::AppInfo> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect();
        self.providers.replace(providers::load(&infos));
        let mut apps: Vec<App> = infos.into_iter().map(App::new).collect();
        apps.sort_by(|a, b| a.name.cmp(&b.name));
        self.apps.replace(apps);
        self.set_query("");
    }

    pub fn set_query(&self, text: &str) {
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.entry.emit_by_name::<()>("search-changed", &[]);
    }

    pub fn focus(&self) {
        self.entry.grab_focus();
    }
}

/// The entries that match, best first, with their second line. Hidden entries are skipped.
fn shell_hits(entries: &[Entry], terms: &[String]) -> Vec<(Entry, String)> {
    let mut hits: Vec<(u8, Entry, String)> = entries
        .iter()
        .filter_map(|e| {
            let score = window_score(&e.title.to_lowercase(), e.keywords, terms)?;
            Some((score, e.clone(), (e.describe)()?))
        })
        .collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().take(MAX_SHELL).map(|(_, e, d)| (e, d)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, exe: &str, desc: &str) -> App {
        let info = gio::AppInfo::create_from_commandline("true", None, gio::AppInfoCreateFlags::NONE).unwrap();
        App { info, name: name.into(), exe: exe.into(), desc: desc.into(), row: OnceCell::new() }
    }

    #[test]
    fn score_ranks_name_start_then_word_then_inside_then_rest() {
        let files = app("gnome files", "/usr/bin/nautilus", "access and organize files");
        assert_eq!(score(&files, ""), Some(0));
        assert_eq!(score(&files, "gno"), Some(0));
        assert_eq!(score(&files, "fil"), Some(1));
        assert_eq!(score(&files, "ome"), Some(2));
        assert_eq!(score(&files, "nautilus"), Some(3));
        assert_eq!(score(&files, "organize"), Some(3));
        assert_eq!(score(&files, "music"), None);
    }

    #[test]
    fn windows_match_title_and_app_name() {
        let terms = |q: &str| q.split_whitespace().map(String::from).collect::<Vec<_>>();
        let (title, app) = ("documentation — mozilla firefox", "firefox");
        assert_eq!(window_score(title, app, &terms("")), None);
        assert_eq!(window_score(title, app, &terms("doc")), Some(0));
        assert_eq!(window_score(title, app, &terms("fire")), Some(0));
        assert_eq!(window_score(title, app, &terms("zilla")), Some(1));
        assert_eq!(window_score(title, app, &terms("fire doc")), Some(0));
        assert_eq!(window_score(title, app, &terms("doc music")), None);
        assert_eq!(window_score("~/projects", "console", &terms("cons")), Some(0));
    }

    #[test]
    fn shell_entries_match_title_and_keywords() {
        let entry = |title: &'static str, keywords: &'static str, shown: bool| Entry {
            title,
            keywords,
            icon: "",
            describe: Rc::new(move || shown.then(|| "Off".to_string())),
            run: Rc::new(|_| {}),
        };
        let entries = [
            entry("Wi-Fi", "wifi wlan", true),
            entry("Bluetooth", "", false),
            entry("Do Not Disturb", "dnd notifications", true),
            entry("Suspend", "sleep", true),
        ];
        let titles = |q: &str| {
            let terms: Vec<String> = q.split_whitespace().map(String::from).collect();
            shell_hits(&entries, &terms).into_iter().map(|(e, _)| e.title).collect::<Vec<_>>()
        };
        assert_eq!(titles("wi-fi"), ["Wi-Fi"]);
        assert_eq!(titles("wifi"), ["Wi-Fi"]);
        assert_eq!(titles("do not disturb"), ["Do Not Disturb"]);
        assert_eq!(titles("sleep"), ["Suspend"]);
        // A missing device hides its entry.
        assert!(titles("bluetooth").is_empty());
        assert!(titles("").is_empty());
    }
}
