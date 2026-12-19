//! App launcher: type to filter, Enter or click to start, arrows to move.

use gtk::prelude::*;
use gtk::gio;
use nirikara_core::island::Island;
use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

const MAX_RESULTS: usize = 30;

pub struct Launcher {
    pub root: gtk::Box,
    entry: gtk::SearchEntry,
    apps: RefCell<Vec<App>>,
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

fn row(app: &gio::AppInfo) -> gtk::ListBoxRow {
    let icon = match app.icon() {
        Some(i) => gtk::Image::from_gicon(&i),
        None => gtk::Image::from_icon_name("application-x-executable"),
    };
    icon.set_pixel_size(32);
    let name = gtk::Label::builder().label(app.display_name()).xalign(0.0).css_classes(["heading"]).build();
    let desc = gtk::Label::builder()
        .label(app.description().unwrap_or_default())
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

impl Launcher {
    pub fn new(island: Weak<Island>) -> Rc<Self> {
        let entry = gtk::SearchEntry::builder().placeholder_text("Search apps").search_delay(0).css_classes(["launcher-entry"]).build();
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
        let this = Rc::new(Self { root, entry: entry.clone(), apps: RefCell::default() });

        // Rows are rebuilt for each query; `shown` maps a row index to its app.
        let shown: Rc<RefCell<Vec<gio::AppInfo>>> = Rc::default();
        let weak = Rc::downgrade(&this);
        let (l, sh) = (list.clone(), shown.clone());
        entry.connect_search_changed(move |e| {
            let Some(this) = weak.upgrade() else { return };
            let query = e.text().to_lowercase();
            let apps = this.apps.borrow();
            // `apps` is sorted by name, so a stable sort on score keeps names in order.
            let mut hits: Vec<(u8, &App)> = apps.iter().filter_map(|a| Some((score(a, query.trim())?, a))).collect();
            hits.sort_by_key(|h| h.0);
            hits.truncate(MAX_RESULTS);
            l.remove_all();
            for (_, app) in &hits {
                l.append(app.row.get_or_init(|| row(&app.info)));
            }
            l.select_row(l.row_at_index(0).as_ref());
            sh.replace(hits.into_iter().map(|(_, a)| a.info.clone()).collect());
        });

        let launch = {
            let (shown, island) = (shown.clone(), island.clone());
            move |index: i32| {
                let Some(app) = usize::try_from(index).ok().and_then(|i| shown.borrow().get(i).cloned()) else {
                    return;
                };
                if nirikara_core::is_fake() {
                    eprintln!("fake mode: {} not launched", app.name());
                } else {
                    nirikara_plugin::launch::app(&app);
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

    /// Fresh app list and empty query each time the launcher opens.
    pub fn reset(&self) {
        let mut apps: Vec<App> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).map(App::new).collect();
        apps.sort_by(|a, b| a.name.cmp(&b.name));
        self.apps.replace(apps);
        self.entry.set_text("");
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

