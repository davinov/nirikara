//! App launcher: type to filter, Enter or click to start, arrows to move.
//! Below the apps, search providers add results from other apps.

use super::providers::{self, Meta, Provider};
use gtk::gio;
use gtk::prelude::*;
use nirikara_core::island::Island;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

const MAX_RESULTS: usize = 30;

pub struct Launcher {
    pub root: gtk::Box,
    entry: gtk::SearchEntry,
    list: gtk::ListBox,
    apps: RefCell<Vec<App>>,
    providers: RefCell<Vec<Rc<Provider>>>,
    /// What each row of the list opens, by index.
    shown: RefCell<Vec<Hit>>,
    /// The apps come first, then the results of each provider, in order.
    app_count: Cell<usize>,
    group_sizes: RefCell<Vec<usize>>,
    /// Grows on each query: late answers to an old one are dropped.
    query: Cell<u64>,
    terms: RefCell<Vec<String>>,
}

#[derive(Clone)]
enum Hit {
    App(gio::AppInfo),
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

/// The title of a provider's group: its app's icon and name.
fn group_header(p: &Provider) -> gtk::Widget {
    let icon = match &p.icon {
        Some(i) => gtk::Image::from_gicon(i),
        None => gtk::Image::from_icon_name("application-x-executable"),
    };
    icon.set_pixel_size(16);
    let name = gtk::Label::builder().label(&p.name).xalign(0.0).css_classes(["heading"]).build();
    let b = gtk::Box::builder().spacing(8).css_classes(["launcher-group"]).build();
    b.append(&icon);
    b.append(&name);
    b.upcast()
}

impl Launcher {
    pub fn new(island: Weak<Island>) -> Rc<Self> {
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
            apps: RefCell::default(),
            providers: RefCell::default(),
            shown: RefCell::default(),
            app_count: Cell::new(0),
            group_sizes: RefCell::default(),
            query: Cell::new(0),
            terms: RefCell::default(),
        });

        // A header above the first result of each provider.
        let weak = Rc::downgrade(&this);
        list.set_header_func(move |row, _| {
            let Some(this) = weak.upgrade() else { return };
            let shown = this.shown.borrow();
            let i = row.index() as usize;
            let header = match (shown.get(i), i.checked_sub(1).and_then(|p| shown.get(p))) {
                (Some(Hit::Result(p, _)), Some(Hit::Result(before, _))) if Rc::ptr_eq(p, before) => None,
                (Some(Hit::Result(p, _)), _) => Some(group_header(p)),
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
                match hit {
                    Hit::App(app) if nirikara_core::is_fake() => eprintln!("fake mode: {} not launched", app.name()),
                    Hit::App(app) => nirikara_plugin::launch::app(&app),
                    Hit::Result(p, id) => p.activate(&id, &this.terms.borrow()),
                }
                if let Some(i) = island.upgrade() {
                    i.collapse();
                }
            }
        };
        let (l, la) = (list.clone(), launch.clone());
        entry.connect_activate(move |_| la(l.selected_row().map_or(0, |r| r.index())));
        list.connect_row_activated(move |_, r| launch(r.index()));

        nirikara_core::widgets::arrow_keys(&this.entry, &list, &scroll);
        this
    }

    /// Shows the apps that match at once, then each provider's results as they come.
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
        self.list.select_row(self.list.row_at_index(0).as_ref());
        self.app_count.set(self.shown.borrow().len());

        let terms: Vec<String> = text.split_whitespace().map(String::from).collect();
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

    /// Puts a provider's results at its place, after the apps and the providers before it.
    fn add_group(&self, k: usize, p: &Rc<Provider>, metas: Vec<Meta>) {
        let metas: Vec<Meta> = metas.into_iter().take(providers::MAX_RESULTS).collect();
        let at = self.app_count.get() + self.group_sizes.borrow()[..k].iter().sum::<usize>();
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
}

