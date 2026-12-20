//! Emoji picker: an island page with a search entry, a grid and a row of
//! categories. The emoji, their names and the recent ones come from GTK (see
//! `data`), so the search speaks the user's language, and the recent emoji are
//! shared with GTK apps. Open it with the `emoji` action (Mod+Period in
//! contrib/niri.kdl). A pick is copied with `wl-copy`, and typed in the focused
//! window with `wtype` when it is installed.

mod data;

use data::Emoji;
use gtk::{gio, glib, pango, prelude::*};
use nirikara_core::island::Island;
use nirikara_core::module::Page;
use nirikara_core::{Module, Registry, Shell, cmd, css};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

pub const MODULE: Module = Module { id: "emoji", title: "Emoji", icon: "face-smile-symbolic", description: "Picks an emoji from a page in the island, and copies or types it.", start, prefs: |_| {} };

/// GTK's groups, with its icons and names. `None` is the recent emoji.
const GROUPS: &[(Option<u32>, &str, &str)] = &[
    (None, "emoji-recent-symbolic", "Recent"),
    (Some(0), "emoji-people-symbolic", "Smileys & People"),
    (Some(1), "emoji-body-symbolic", "Body & Clothing"),
    (Some(3), "emoji-nature-symbolic", "Animals & Nature"),
    (Some(4), "emoji-food-symbolic", "Food & Drink"),
    (Some(5), "emoji-travel-symbolic", "Travel & Places"),
    (Some(6), "emoji-activities-symbolic", "Activities"),
    (Some(7), "emoji-objects-symbolic", "Objects"),
    (Some(8), "emoji-symbols-symbolic", "Symbols"),
    (Some(9), "emoji-flags-symbolic", "Flags"),
];

fn start(_: &Rc<Shell>, reg: &mut Registry) {
    reg.css(css!("emoji/style.css"));
    // Loaded on the first open, then shared by the islands of all outputs.
    let all: Rc<OnceCell<Vec<Rc<Emoji>>>> = Rc::default();
    reg.page("emoji", true, move |ctx| {
        let picker = Picker::new(all.clone(), ctx.island.clone());
        let p = picker.clone();
        Page { widget: picker.root.clone().upcast(), on_show: Some(Box::new(move || p.reset())), on_hide: None }
    });
    reg.find_page("Emoji", "emoticon smiley symbols", "face-smile-symbolic", "emoji");
    reg.gallery_story("Emoji", |i| i.show("emoji"));
    reg.gallery_story("Emoji: nothing found", |i| {
        i.show("emoji");
        if let Some(e) = find_entry(&i.root, false) {
            e.set_text("xyzzy");
        }
    });
}

/// The search entry of the emoji page, for the gallery.
fn find_entry(w: &gtk::Widget, inside: bool) -> Option<gtk::SearchEntry> {
    let inside = inside || w.has_css_class("emoji");
    if let Some(e) = w.downcast_ref::<gtk::SearchEntry>().filter(|_| inside) {
        return Some(e.clone());
    }
    std::iter::successors(w.first_child(), |c| c.next_sibling()).find_map(|c| find_entry(&c, inside))
}

struct Picker {
    root: gtk::Box,
    entry: gtk::SearchEntry,
    grid: gtk::FlowBox,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    groups: Vec<gtk::ToggleButton>,
    all: Rc<OnceCell<Vec<Rc<Emoji>>>>,
    /// The emoji of the grid, in its order: the recent ones, then the others.
    shown: RefCell<Vec<Rc<Emoji>>>,
    recent: Cell<usize>,
    filled: Cell<bool>,
    terms: RefCell<Vec<String>>,
    settings: Option<gio::Settings>,
    island: Weak<Island>,
}

impl Picker {
    fn new(all: Rc<OnceCell<Vec<Rc<Emoji>>>>, island: Weak<Island>) -> Rc<Self> {
        let entry = gtk::SearchEntry::builder().placeholder_text("Search emoji").hexpand(true).build();
        let grid = gtk::FlowBox::builder()
            .homogeneous(true)
            .max_children_per_line(12)
            .selection_mode(gtk::SelectionMode::None)
            .valign(gtk::Align::Start)
            .css_classes(["emoji-grid"])
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(300)
            .child(&grid)
            .build();
        let bar = gtk::Box::builder().homogeneous(true).css_classes(["emoji-groups"]).build();
        let mut groups: Vec<gtk::ToggleButton> = Vec::new();
        for &(_, icon, name) in GROUPS {
            let name = glib::dpgettext2(Some("gtk40"), "emoji category", name);
            let b = gtk::ToggleButton::builder().icon_name(icon).tooltip_text(name.as_str()).css_classes(["flat", "circular"]).build();
            nirikara_core::widgets::name(&b, &name);
            if let Some(first) = groups.first() {
                b.set_group(Some(first));
            }
            bar.append(&b);
            groups.push(b);
        }
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .width_request(480)
            .css_classes(["island-page", "panel", "emoji"])
            .build();
        root.append(&entry);
        let empty = gtk::Label::builder().label("No emoji found").css_classes(["dim-label"]).height_request(300).visible(false).build();
        root.append(&scroll);
        root.append(&empty);
        root.append(&bar);

        let this = Rc::new(Self {
            root,
            entry,
            grid,
            scroll,
            empty,
            groups,
            all,
            shown: RefCell::default(),
            recent: Cell::new(0),
            filled: Cell::new(false),
            terms: RefCell::default(),
            settings: data::settings(),
            island,
        });
        this.connect();
        this
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.grid.set_filter_func(move |child| weak.upgrade().is_none_or(|p| p.visible(child.index())));
        let weak = Rc::downgrade(self);
        self.entry.connect_search_changed(move |e| {
            let Some(p) = weak.upgrade() else { return };
            p.terms.replace(data::fold(&e.text()));
            p.grid.invalidate_filter();
            p.scroll.vadjustment().set_value(0.0);
            p.show_empty();
        });
        // Typing while the grid has the focus goes to the search.
        // Not the entry's key capture: it would also take the arrow keys.
        let typing = gtk::EventControllerKey::new();
        let entry = self.entry.clone();
        typing.connect_key_pressed(move |_, key, _, state| {
            let Some(c) = key.to_unicode().filter(|c| !c.is_control()) else { return glib::Propagation::Proceed };
            if state.intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK) {
                return glib::Propagation::Proceed;
            }
            entry.grab_focus();
            let mut end = -1;
            entry.insert_text(&c.to_string(), &mut end);
            entry.set_position(-1);
            glib::Propagation::Stop
        });
        self.grid.add_controller(typing);
        let weak = Rc::downgrade(self);
        self.entry.connect_activate(move |e| {
            let Some(p) = weak.upgrade() else { return };
            // The search runs after a short delay: Enter may come first.
            p.terms.replace(data::fold(&e.text()));
            if let Some(i) = p.first_visible() {
                p.pick(i);
            }
        });
        let weak = Rc::downgrade(self);
        self.grid.connect_child_activated(move |_, child| {
            if let Some(p) = weak.upgrade() {
                p.pick(child.index() as usize);
            }
        });

        // Down goes from the search into the grid, Up from its first row back.
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(p) = weak.upgrade().filter(|_| key == gtk::gdk::Key::Down) else { return glib::Propagation::Proceed };
            // Through the grid, not the cell: the grid then knows where its cursor is.
            p.grid.child_focus(gtk::DirectionType::TabForward);
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);
        let entry = self.entry.clone();
        self.grid.connect_keynav_failed(move |_, direction| match direction {
            gtk::DirectionType::Up => entry.grab_focus().into(),
            _ => glib::Propagation::Proceed,
        });

        for (b, &(group, _, _)) in self.groups.iter().zip(GROUPS) {
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.jump(group);
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.scroll.vadjustment().connect_value_changed(move |adj| {
            if let Some(p) = weak.upgrade() {
                p.follow(adj.value());
            }
        });
    }

    /// Empty search and the recent emoji first, each time the page opens.
    fn reset(self: &Rc<Self>) {
        self.entry.set_text("");
        self.terms.replace(Vec::new());
        self.scroll.set_visible(true);
        self.empty.set_visible(false);
        self.refresh_recent();
        if !self.filled.replace(true) {
            self.fill();
        }
        self.grid.invalidate_filter();
        self.scroll.vadjustment().set_value(0.0);
        self.follow(0.0);
        self.entry.grab_focus();
    }

    /// Puts the recent emoji first in the grid, in place of the old ones.
    fn refresh_recent(&self) {
        let mut shown = self.shown.borrow_mut();
        for _ in 0..self.recent.get() {
            if let Some(c) = self.grid.child_at_index(0) {
                self.grid.remove(&c);
            }
        }
        shown.drain(..self.recent.get());
        let max = max_width();
        let recent = self.settings.iter().flat_map(data::recent).map(Rc::new);
        let cells: Vec<_> = recent.filter_map(|e| cell(&e, max).map(|c| (e, c))).collect();
        self.recent.set(cells.len());
        for (i, (e, c)) in cells.into_iter().enumerate() {
            self.grid.insert(&c, i as i32);
            shown.insert(i, e);
        }
        self.groups[0].set_sensitive(self.recent.get() > 0);
    }

    /// Adds the emoji a few at a time, so the page opens at once.
    fn fill(self: &Rc<Self>) {
        let all = self.all.get_or_init(|| data::load().into_iter().map(Rc::new).collect()).clone();
        let max = max_width();
        let mut next = 0;
        let weak = Rc::downgrade(self);
        glib::idle_add_local(move || {
            let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
            let start = Instant::now();
            while let Some(e) = all.get(next) {
                next += 1;
                if let Some(c) = cell(e, max) {
                    // Pushed first: the filter reads it when the cell goes in.
                    p.shown.borrow_mut().push(e.clone());
                    p.grid.append(&c);
                }
                if start.elapsed() > Duration::from_millis(4) {
                    // A search may have run before its emoji were added.
                    p.show_empty();
                    return glib::ControlFlow::Continue;
                }
            }
            p.show_empty();
            glib::ControlFlow::Break
        });
    }

    fn visible(&self, index: i32) -> bool {
        let terms = self.terms.borrow();
        if terms.is_empty() {
            return true;
        }
        let Some(e) = usize::try_from(index).ok().and_then(|i| self.shown.borrow().get(i).cloned()) else { return true };
        // The recent ones are also in their group: shown once.
        index as usize >= self.recent.get() && e.matches(&terms)
    }

    /// Shows "No emoji found" in place of the grid when nothing matches.
    fn show_empty(&self) {
        let none = self.first_visible().is_none();
        self.scroll.set_visible(!none);
        self.empty.set_visible(none);
    }

    fn first_visible(&self) -> Option<usize> {
        let len = self.shown.borrow().len();
        (0..len).find(|&i| self.visible(i as i32))
    }

    fn pick(&self, index: usize) {
        let Some(e) = self.shown.borrow().get(index).cloned() else { return };
        if let Some(s) = self.settings.as_ref().filter(|_| !nirikara_core::is_fake()) {
            data::remember(s, &e);
        }
        if let Some(i) = self.island.upgrade() {
            i.collapse();
        }
        type_emoji(e.text.clone());
    }

    /// Scrolls to the first emoji of `group`. `None` is the top.
    fn jump(&self, group: Option<u32>) {
        let first = {
            let shown = self.shown.borrow();
            group.and_then(|g| (self.recent.get()..shown.len()).find(|&i| shown[i].group == g))
        };
        let y = first
            .and_then(|i| self.grid.child_at_index(i as i32))
            .and_then(|c| c.compute_point(&self.grid, &gtk::graphene::Point::zero()))
            .map_or(0.0, |p| f64::from(p.y()));
        self.scroll.vadjustment().set_value(y);
    }

    /// Marks the group at the top of the grid. A row can hold the end of a
    /// group and the start of the next: the last emoji of the row decides.
    fn follow(&self, y: f64) {
        let index = self.grid.child_at_pos(self.grid.width() - 2, y as i32 + 1).map(|c| c.index() as usize);
        let group = match index {
            // At the very top, the recent emoji come first, even in a shared row.
            _ if y < 1.0 => None,
            Some(i) if i >= self.recent.get() => self.shown.borrow().get(i).map(|e| e.group),
            _ => None,
        };
        // Group 2 is GTK's "components" (skin tones, hair): it shows in Body.
        let group = group.map(|g| if g == 2 { 1 } else { g });
        if let Some(b) = GROUPS.iter().position(|&(g, ..)| g == group).and_then(|i| self.groups.get(i)) {
            b.set_active(true);
        }
    }
}

/// An emoji cell. None when the font cannot draw it as one emoji.
fn cell(e: &Emoji, max: i32) -> Option<gtk::FlowBoxChild> {
    let label = big_label(&e.text);
    let layout = label.layout();
    if layout.unknown_glyphs_count() > 0 || f64::from(layout.extents().0.width()) >= 1.5 * f64::from(max) {
        return None;
    }
    let child = gtk::FlowBoxChild::builder().child(&label).tooltip_text(&e.name).build();
    nirikara_core::widgets::name(&child, &e.name);
    Some(child)
}

fn big_label(text: &str) -> gtk::Label {
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFloat::new_scale(pango::SCALE_X_LARGE));
    gtk::Label::builder().label(text).attributes(&attrs).build()
}

/// The width of one emoji, as GTK measures it.
fn max_width() -> i32 {
    big_label("🙂").layout().extents().0.width()
}

/// Copies the emoji, then types it if `wtype` is there.
fn type_emoji(text: String) {
    cmd::spawn(&["wl-copy", "--", &text]);
    if glib::find_program_in_path("wtype").is_none() {
        return;
    }
    // shortcut: a fixed wait for niri to give the focus back to the window; wait on a focus event if it types too early.
    glib::timeout_add_local_once(Duration::from_millis(150), move || cmd::spawn(&["wtype", "--", &text]));
}
