//! Short feedback under the island: one glass pane with a row per message.
//! Volume and brightness share the "level" row; a screen notice gets its own
//! row, so a notice and the volume can show at the same time. Each row hides
//! on its own timer, and the pane shrinks with it.

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The row of volume and brightness.
pub const LEVEL: &str = "level";

/// What a row shows.
pub enum Content<'a> {
    /// An icon and a level bar, from 0 to 1.
    Level(f64),
    /// An icon and a short text.
    Text(&'a str),
}

struct Row {
    key: String,
    reveal: gtk::Revealer,
    icon: gtk::Image,
    bar: Option<gtk::LevelBar>,
    label: Option<gtk::Label>,
    /// Bumped on each flash, so only the last one hides the row.
    flash: Cell<u64>,
}

pub struct Osd {
    pub root: gtk::Box,
    rows: RefCell<Vec<Rc<Row>>>,
    me: Weak<Osd>,
    /// Called when the first row shows (true) and when the last one leaves (false).
    on_shown: RefCell<Option<Box<dyn Fn(bool)>>>,
}

impl Osd {
    pub fn new() -> Rc<Self> {
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["glass", "island-page", "osd-pane"]).build();
        Rc::new_cyclic(|me| Osd { root, rows: RefCell::default(), me: me.clone(), on_shown: RefCell::default() })
    }

    pub fn connect_shown(&self, f: impl Fn(bool) + 'static) {
        self.on_shown.replace(Some(Box::new(f)));
    }

    fn notify(&self, shown: bool) {
        if let Some(f) = self.on_shown.borrow().as_ref() {
            f(shown);
        }
    }

    /// A row is on screen.
    pub fn shown(&self) -> bool {
        self.rows.borrow().iter().any(|r| r.reveal.reveals_child())
    }

    /// Shows `content` in the row `key` for `ms`. The row is made if needed, at the bottom.
    pub fn flash(&self, key: &str, icon: &str, content: Content, ms: u32) {
        let was_shown = self.shown();
        let row = self.row(key, &content);
        row.icon.set_icon_name(Some(icon));
        match content {
            Content::Level(level) => {
                if let Some(bar) = &row.bar {
                    bar.set_value(level.clamp(0.0, 1.0));
                }
            }
            Content::Text(text) => {
                if let Some(label) = &row.label {
                    label.set_label(text);
                }
            }
        }
        row.reveal.set_reveal_child(true);
        if !was_shown {
            self.notify(true);
        }
        let flash = row.flash.get() + 1;
        row.flash.set(flash);
        let (weak, r) = (self.me.clone(), Rc::downgrade(&row));
        glib::timeout_add_local_once(Duration::from_millis(ms.into()), move || {
            let (Some(this), Some(row)) = (weak.upgrade(), r.upgrade()) else { return };
            if row.flash.get() == flash {
                this.hide(&row);
            }
        });
    }

    /// Slides the row away, then drops it. The last row hides the pane at once:
    /// the pane slides up with it.
    fn hide(&self, row: &Rc<Row>) {
        let last = self.rows.borrow().iter().filter(|r| r.reveal.reveals_child()).count() == 1;
        row.reveal.set_reveal_child(false);
        if last {
            self.notify(false);
        }
        let (weak, r) = (self.me.clone(), Rc::downgrade(row));
        let ms = row.reveal.transition_duration();
        glib::timeout_add_local_once(Duration::from_millis(ms.into()), move || {
            let (Some(this), Some(row)) = (weak.upgrade(), r.upgrade()) else { return };
            // Flashed again meanwhile: it stays.
            if !row.reveal.reveals_child() {
                this.root.remove(&row.reveal);
                this.rows.borrow_mut().retain(|x| !Rc::ptr_eq(x, &row));
            }
        });
    }

    fn row(&self, key: &str, content: &Content) -> Rc<Row> {
        if let Some(row) = self.rows.borrow().iter().find(|r| r.key == key) {
            return row.clone();
        }
        let icon = gtk::Image::new();
        let line = gtk::Box::builder().spacing(12).css_classes(["osd-row"]).build();
        line.append(&icon);
        let (bar, label) = match content {
            Content::Level(_) => {
                let bar = gtk::LevelBar::builder().width_request(160).hexpand(true).valign(gtk::Align::Center).build();
                // One color at every level: Adwaita styles the default "high" range (over 75 %) differently.
                for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
                    bar.remove_offset_value(Some(name));
                }
                line.append(&bar);
                (Some(bar), None)
            }
            Content::Text(_) => {
                let label = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(32).build();
                line.append(&label);
                (None, Some(label))
            }
        };
        // Only the first row's reveal shows at once: the pane slides in with it.
        let first = !self.shown();
        let reveal = gtk::Revealer::builder()
            .child(&line)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(150)
            .reveal_child(first)
            .build();
        self.root.append(&reveal);
        let row = Rc::new(Row { key: key.into(), reveal, icon, bar, label, flash: Cell::new(0) });
        self.rows.borrow_mut().push(row.clone());
        row
    }
}
