//! App launcher: type to filter, Enter or click to start, arrows to move.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use niri_shell_core::island::Island;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

const MAX_RESULTS: usize = 30;

pub struct Launcher {
    pub root: gtk::Box,
    entry: gtk::SearchEntry,
    apps: RefCell<Vec<gio::AppInfo>>,
}

/// Lower is better; `None` hides the app.
fn score(app: &gio::AppInfo, query: &str) -> Option<u8> {
    let name = app.display_name().to_lowercase();
    if query.is_empty() || name.starts_with(query) {
        return Some(0);
    }
    if name.split_whitespace().any(|w| w.starts_with(query)) {
        return Some(1);
    }
    if name.contains(query) {
        return Some(2);
    }
    let exe = app.executable().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    let desc = app.description().map(|d| d.to_lowercase()).unwrap_or_default();
    (exe.contains(query) || desc.contains(query)).then_some(3)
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
        let entry = gtk::SearchEntry::builder().placeholder_text("Search apps").css_classes(["launcher-entry"]).build();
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
            let mut hits: Vec<(u8, gio::AppInfo)> =
                this.apps.borrow().iter().filter_map(|a| Some((score(a, query.trim())?, a.clone()))).collect();
            hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.display_name().cmp(&b.1.display_name())));
            hits.truncate(MAX_RESULTS);
            l.remove_all();
            for (_, app) in &hits {
                l.append(&row(app));
            }
            l.select_row(l.row_at_index(0).as_ref());
            sh.replace(hits.into_iter().map(|(_, a)| a).collect());
        });

        let launch = {
            let (shown, island) = (shown.clone(), island.clone());
            move |index: i32| {
                let Some(app) = usize::try_from(index).ok().and_then(|i| shown.borrow().get(i).cloned()) else {
                    return;
                };
                let ctx = gdk::Display::default().map(|d| d.app_launch_context());
                if niri_shell_core::is_fake() {
                    eprintln!("fake mode: {} not launched", app.name());
                } else if let Err(e) = app.launch(&[], ctx.as_ref()) {
                    eprintln!("launcher: {e}");
                }
                if let Some(i) = island.upgrade() {
                    i.collapse();
                }
            }
        };
        let (l, la) = (list.clone(), launch.clone());
        entry.connect_activate(move |_| la(l.selected_row().map_or(0, |r| r.index())));
        list.connect_row_activated(move |_, r| launch(r.index()));

        // Up and Down move the selection while the entry keeps the focus.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = match key {
                gdk::Key::Down => 1,
                gdk::Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            let i = list.selected_row().map_or(0, |r| r.index() + step);
            if let Some(r) = list.row_at_index(i) {
                list.select_row(Some(&r));
                if let Some(b) = r.compute_bounds(&list) {
                    scroll.vadjustment().clamp_page(b.y().into(), (b.y() + b.height()).into());
                }
            }
            glib::Propagation::Stop
        });
        this.entry.add_controller(keys);
        this
    }

    /// Fresh app list and empty query each time the launcher opens.
    pub fn reset(&self) {
        self.apps.replace(gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect());
        self.entry.set_text("");
        self.entry.emit_by_name::<()>("search-changed", &[]);
    }

    pub fn focus(&self) {
        self.entry.grab_focus();
    }
}
