//! Settings > Modules > App Launcher: the apps that add search results, as in
//! GNOME Settings > Search. The choices are GNOME's own keys, so the launcher,
//! GNOME Settings and GNOME Shell all follow the same ones.

use super::providers::{self, Choices, Info};
use adw::prelude::*;
use gtk::gio;
use nirikara_core::prefs::{Prefs, switch_row};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// One provider's row, and its menu actions.
struct Entry {
    id: String,
    row: adw::ActionRow,
    up: gio::SimpleAction,
    down: gio::SimpleAction,
}

pub fn add(p: &mut Prefs) {
    let Some(gs) = providers::settings() else { return };
    let choices = Rc::new(RefCell::new(Choices::read(&gs)));
    let apps: Vec<gio::AppInfo> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect();
    let mut list = providers::installed(&apps);
    choices.borrow().sort(&mut list);

    let rows = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    rows.set_sensitive(!choices.borrow().off);
    let g = gs.clone();
    let r = rows.clone();
    let all = switch_row("Results From Other Apps", !choices.borrow().off, move |on| {
        r.set_sensitive(on);
        if let Err(e) = g.set_boolean("disable-external", !on) {
            eprintln!("cannot save search providers: {e}");
        }
    });
    all.set_subtitle("Files, settings and more, under the apps");
    p.row("shell", "Search", &all);
    if nirikara_core::is_fake() || nirikara_core::cmd::has_gnome_settings() {
        let link = adw::ActionRow::builder()
            .title("Search Locations")
            .subtitle("The folders Files searches, in GNOME Settings")
            .activatable(true)
            .build();
        link.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        link.connect_activated(|_| nirikara_core::cmd::open_gnome_settings("search"));
        p.row("shell", "Search", &link);
    }

    if list.is_empty() {
        let none = adw::ActionRow::builder()
            .title("No App Adds Results")
            .subtitle("Apps like Files, Settings or Calculator add their own results once installed")
            .build();
        rows.append(&none);
    }
    let entries: Rc<RefCell<Vec<Entry>>> = Rc::default();
    let mover = Rc::new(Mover { rows: rows.clone(), entries: entries.clone(), gs: gs.clone() });
    for info in list {
        let e = entry(&info, &gs, &choices, Rc::downgrade(&mover));
        rows.append(&e.row);
        entries.borrow_mut().push(e);
    }
    mover.update();
    p.row("shell", "Search Results", &rows);
    // The rows keep the mover alive; its actions only hold a weak link.
    rows.connect_destroy(move |_| {
        let _ = &mover;
    });
}

/// The row for one provider: its app, a switch and a menu to move it.
fn entry(info: &Info, gs: &gio::Settings, choices: &Rc<RefCell<Choices>>, mover: Weak<Mover>) -> Entry {
    let row = adw::ActionRow::builder().title(info.name.as_str()).use_markup(false).build();
    let icon = match &info.icon {
        Some(i) => gtk::Image::from_gicon(i),
        None => gtk::Image::from_icon_name("application-x-executable"),
    };
    icon.set_icon_size(gtk::IconSize::Large);
    row.add_prefix(&icon);

    let switch = gtk::Switch::builder()
        .active(choices.borrow().allows(&info.id, info.default_disabled))
        .valign(gtk::Align::Center)
        .build();
    let (g, c, id, off) = (gs.clone(), choices.clone(), info.id.clone(), info.default_disabled);
    switch.connect_active_notify(move |s| c.borrow_mut().set(&g, &id, off, s.is_active()));
    row.add_suffix(&switch);
    row.set_activatable_widget(Some(&switch));

    let actions = gio::SimpleActionGroup::new();
    let action = |name: &str, step: i32| {
        let a = gio::SimpleAction::new(name, None);
        let (m, id) = (mover.clone(), info.id.clone());
        a.connect_activate(move |_, _| {
            if let Some(m) = m.upgrade() {
                m.step(&id, step);
            }
        });
        actions.add_action(&a);
        a
    };
    let (up, down) = (action("move-up", -1), action("move-down", 1));
    row.insert_action_group("row", Some(&actions));
    let menu = gio::Menu::new();
    menu.append(Some("Move Up"), Some("row.move-up"));
    menu.append(Some("Move Down"), Some("row.move-down"));
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&menu)
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    nirikara_core::widgets::name(&button, "Move");
    row.add_suffix(&button);
    Entry { id: info.id.clone(), row, up, down }
}

/// Moves the rows, and saves their order.
struct Mover {
    rows: gtk::ListBox,
    entries: Rc<RefCell<Vec<Entry>>>,
    gs: gio::Settings,
}

impl Mover {
    /// Moves `id` one place up (-1) or down (1).
    fn step(&self, id: &str, step: i32) {
        {
            let mut entries = self.entries.borrow_mut();
            let Some(from) = entries.iter().position(|e| e.id == id) else { return };
            let Some(to) = from.checked_add_signed(step as isize).filter(|&to| to < entries.len()) else { return };
            entries.swap(from, to);
            let row = &entries[to].row;
            self.rows.remove(row);
            self.rows.insert(row, to as i32);
            let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
            providers::save_order(&self.gs, &ids);
        }
        self.update();
    }

    /// The first row cannot move up, the last one down.
    fn update(&self) {
        let entries = self.entries.borrow();
        for (i, e) in entries.iter().enumerate() {
            e.up.set_enabled(i > 0);
            e.down.set_enabled(i + 1 < entries.len());
        }
    }
}
