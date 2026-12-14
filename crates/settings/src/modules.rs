//! A module's page: its switch, then its own options.

use crate::add_groups;
use crate::sidebar::{Panel, Section};
use adw::prelude::*;
use nirikara_config::Config;
use nirikara_core::Module;
use crate::keyboard::Shortcuts;
use nirikara_core::prefs::{Edit, set, switch_row};
use std::rc::Rc;

type Row = (&'static str, &'static str, &'static str, gtk::Widget);

/// `own`: (title, icon, page) of a page of the module's own (Background). The
/// switch goes on top of it.
pub fn panel(
    m: &Module,
    rows: &[Row],
    own: Option<(&str, &str, &adw::PreferencesPage)>,
    shortcuts: &Rc<Shortcuts>,
    c: &Config,
    e: &Edit,
) -> Panel {
    let on = !c.modules.disabled.iter().any(|d| d == m.id);
    let id = m.id;
    let save = set(e, move |c, on: bool| {
        c.modules.disabled.retain(|d| d != id);
        if !on {
            c.modules.disabled.push(id.to_string());
        }
    });
    let sc = shortcuts.clone();
    let switch = switch_row("Enabled", on, move |on| {
        save(on);
        sc.module_toggled(id, on);
    });
    switch.set_subtitle("A module that is off does not run at all");

    let first = adw::PreferencesGroup::builder().description(m.description).build();
    first.add(&switch);
    let (title, icon, page) = match own {
        Some((title, icon, page)) => {
            page.insert(&first, 0);
            (title, icon, page.clone())
        }
        None => {
            let page = adw::PreferencesPage::new();
            page.add(&first);
            let own_rows: Vec<Row> = rows.iter().filter(|r| r.0 == m.id && r.1 == "shell").cloned().collect();
            add_groups(&page, &own_rows);
            if let Some(keys) = shortcuts.group(m.id) {
                page.add(&keys);
            }
            (m.title, m.icon, page)
        }
    };

    // The sidebar switch drives the page's switch, which saves.
    let toggle = gtk::Switch::builder().valign(gtk::Align::Center).tooltip_text("Enabled").build();
    switch.bind_property("active", &toggle, "active").bidirectional().sync_create().build();
    let section = if m.id.starts_with("plugin.") { Section::Plugins } else { Section::Modules };
    Panel { id: format!("module:{}", m.id), title: title.into(), icon: icon.into(), section, page: page.upcast(), suffix: Some(toggle.upcast()) }
}
