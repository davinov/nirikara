//! The clipboard page: type to filter, Enter or click to copy an entry back.

use super::history::{Entry, History};
use gtk::prelude::*;
use nirikara_core::island::Island;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub struct Page {
    pub root: gtk::Box,
    entry: gtk::SearchEntry,
}

/// A row: the entry, then Pin and Remove buttons.
fn row(entry: &Entry, pinned: bool, history: &Rc<History>) -> gtk::ListBoxRow {
    let child: gtk::Widget = match entry {
        Entry::Text(s) => gtk::Label::builder()
            .label(s.trim())
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .lines(2)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build()
            .upcast(),
        Entry::Image { texture, .. } => gtk::Picture::builder()
            .paintable(texture)
            .content_fit(gtk::ContentFit::Contain)
            .height_request(72)
            .halign(gtk::Align::Start)
            .css_classes(["clipboard-image"])
            .build()
            .upcast(),
    };
    child.set_margin_top(6);
    child.set_margin_bottom(6);
    child.set_margin_start(8);
    child.set_hexpand(true);
    let button = |icon: &str, tip: &str| {
        let b = gtk::Button::builder()
            .icon_name(icon)
            .tooltip_text(tip)
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "clipboard-action"])
            .build();
        nirikara_core::widgets::name(&b, tip);
        b
    };
    let pin = button("view-pin-symbolic", if pinned { "Unpin" } else { "Pin" });
    if pinned {
        pin.add_css_class("pinned");
    }
    let remove = button("window-close-symbolic", "Remove");
    let (h, e) = (Rc::downgrade(history), entry.clone());
    pin.connect_clicked(move |_| h.upgrade().into_iter().for_each(|h| h.toggle_pin(&e)));
    let (h, e) = (Rc::downgrade(history), entry.clone());
    remove.connect_clicked(move |_| h.upgrade().into_iter().for_each(|h| h.remove(&e)));
    let line = gtk::Box::builder().spacing(2).margin_end(4).build();
    line.append(&child);
    line.append(&pin);
    line.append(&remove);
    gtk::ListBoxRow::builder().child(&line).build()
}

fn matches(entry: &Entry, query: &str) -> bool {
    match entry {
        Entry::Text(s) => query.is_empty() || s.to_lowercase().contains(query),
        Entry::Image { .. } => query.is_empty(),
    }
}

impl Page {
    pub fn new(history: &Rc<History>, island: Weak<Island>) -> Rc<Self> {
        let entry = gtk::SearchEntry::builder().placeholder_text("Search clipboard").hexpand(true).build();
        let clear = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Clear History (pinned entries stay)")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        nirikara_core::widgets::name(&clear, "Clear History");
        let top = gtk::Box::builder().spacing(8).build();
        top.append(&entry);
        top.append(&clear);

        let list =
            gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).css_classes(["clipboard-list"]).build();
        let empty = gtk::Label::builder()
            .css_classes(["dim-label"])
            .wrap(true)
            .justify(gtk::Justification::Center)
            .margin_top(24)
            .margin_bottom(24)
            .build();
        let em = empty.clone();
        let t = top.clone();
        history.missing.subscribe(move |&missing| {
            // Nothing to search or clear: only the message shows.
            t.set_visible(!missing);
            em.set_label(match missing {
                true => "Clipboard history needs wl-clipboard.\nInstall it, and copies show up here.",
                false => "Nothing copied yet",
            })
        });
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
            .css_classes(["island-page", "panel", "clipboard"])
            .build();
        root.append(&top);
        root.append(&scroll);
        // A plain label, not the list's placeholder: that one is never drawn in the island.
        root.append(&empty);

        // Rows are rebuilt on each change; `shown` maps a row index to its entry.
        let shown: Rc<RefCell<Vec<Entry>>> = Rc::default();
        let refresh = {
            let (h, e, l, sh) = (Rc::downgrade(history), entry.clone(), list.clone(), shown.clone());
            let (sc, em) = (scroll.clone(), empty.clone());
            move || {
                let Some(h) = h.upgrade() else { return };
                let query = e.text().trim().to_lowercase();
                let pinned = h.pinned.get();
                let all = pinned.iter().cloned().chain(h.entries.get());
                let hits: Vec<Entry> = all.filter(|x| matches(x, &query)).collect();
                l.remove_all();
                for x in &hits {
                    l.append(&row(x, pinned.contains(x), &h));
                }
                l.select_row(l.row_at_index(0).as_ref());
                sc.set_visible(!hits.is_empty());
                em.set_visible(hits.is_empty());
                sh.replace(hits);
            }
        };
        let r = refresh.clone();
        entry.connect_search_changed(move |_| r());
        let r = refresh.clone();
        history.entries.subscribe(move |_| r());
        let r = refresh.clone();
        history.pinned.subscribe(move |_| r());

        let h = history.clone();
        clear.connect_clicked(move |_| h.clear());

        let copy = {
            let (h, shown) = (history.clone(), shown.clone());
            move |index: i32| {
                let Some(x) = usize::try_from(index).ok().and_then(|i| shown.borrow().get(i).cloned()) else { return };
                h.copy(&x);
                if let Some(i) = island.upgrade() {
                    i.collapse();
                }
            }
        };
        let (l, c) = (list.clone(), copy.clone());
        entry.connect_activate(move |_| c(l.selected_row().map_or(0, |r| r.index())));
        list.connect_row_activated(move |_, r| copy(r.index()));
        nirikara_core::widgets::arrow_keys(&entry, &list, &scroll);
        Rc::new(Self { root, entry })
    }

    /// Empty query and focus each time the page opens.
    pub fn reset(&self) {
        self.entry.set_text("");
        self.entry.emit_by_name::<()>("search-changed", &[]);
        self.entry.grab_focus();
    }
}
