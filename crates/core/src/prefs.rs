//! The settings app's side of a module: rows for its options.
//! Rows go into the module's own page in the Modules tab (or the Appearance tab),
//! in groups by title; a module may also add a whole tab.

use adw::prelude::*;
use niri_shell_config::Config;
use std::rc::Rc;

/// Saves one change to the config.
pub type Edit = Rc<dyn Fn(&mut dyn FnMut(&mut Config))>;

pub struct Prefs {
    /// The config shown when the window opens.
    pub config: Config,
    pub edit: Edit,
    /// The module whose options are being added; set by the settings app.
    pub module: &'static str,
    /// (module, tab, group title, row), in the order the modules add them.
    pub rows: Vec<(&'static str, &'static str, &'static str, gtk::Widget)>,
    /// (module, name, title, icon, page): a whole page of its own in the sidebar.
    pub pages: Vec<(&'static str, &'static str, &'static str, &'static str, adw::PreferencesPage)>,
}

impl Prefs {
    pub fn new(config: Config, edit: Edit) -> Self {
        Self { config, edit, module: "", rows: Vec::new(), pages: Vec::new() }
    }

    /// A row in `tab`, in the group titled `group`. "shell" means the module's
    /// own page in the Modules tab; "appearance" the Appearance tab.
    pub fn row(&mut self, tab: &'static str, group: &'static str, row: &impl IsA<gtk::Widget>) {
        self.rows.push((self.module, tab, group, row.clone().upcast()));
    }

    pub fn page(&mut self, name: &'static str, title: &'static str, icon: &'static str, page: adw::PreferencesPage) {
        self.pages.push((self.module, name, title, icon, page));
    }

    /// A setter for one config field, for the row callbacks.
    pub fn set<T: Clone + 'static>(&self, f: impl Fn(&mut Config, T) + 'static) -> impl Fn(T) + 'static {
        set(&self.edit, f)
    }
}

pub fn set<T: Clone + 'static>(edit: &Edit, f: impl Fn(&mut Config, T) + 'static) -> impl Fn(T) + 'static {
    let edit = edit.clone();
    move |v: T| edit(&mut |c| f(c, v.clone()))
}

pub fn switch_row(title: &str, active: bool, on_change: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    row.connect_active_notify(move |r| on_change(r.is_active()));
    row
}

pub fn spin_row(
    title: &str,
    min: f64,
    max: f64,
    step: f64,
    value: f64,
    on_change: impl Fn(f64) + 'static,
) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    row.set_value(value);
    row.connect_value_notify(move |r| on_change(r.value()));
    row
}

pub fn entry_row(title: &str, text: &str, on_apply: impl Fn(String) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).text(text).show_apply_button(true).build();
    row.connect_apply(move |r| on_apply(r.text().to_string()));
    row
}

pub fn group(title: &str, description: Option<&str>, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    g.set_description(description);
    for r in rows {
        g.add(*r);
    }
    g
}
