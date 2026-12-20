//! The Modules page: one switch per module, by group. And the pages of the
//! modules that have options, shown in the sidebar while the module is on.

use crate::add_groups;
use crate::keyboard::Shortcuts;
use crate::sidebar::{Panel, Section};
use adw::prelude::*;
use nirikara_config::Config;
use nirikara_core::Module;
use nirikara_core::prefs::{Edit, Prefs, set, switch_row};
use std::rc::Rc;

type Row = (&'static str, &'static str, &'static str, gtk::Widget);

/// The module groups on the Modules page, in order. Inside a group, modules
/// keep the shell's order. A module missing here goes under "Other".
const GROUPS: &[(&str, &[&str])] = &[
    ("Connections", &["network", "bluetooth", "drives", "thunderbolt"]),
    ("Sound & Media", &["sound", "media", "screenshots", "mirror", "glow"]),
    ("Display", &["brightness", "kbd_backlight", "dark_style", "night_light", "accessibility", "background"]),
    ("Desktop", &["launcher", "clipboard", "emoji", "monitor", "keyboard", "dock", "window-title", "tray", "workspaces"]),
    ("Notifications", &["notifications", "events"]),
    ("Power", &["power_profiles", "power", "battery"]),
    ("Privacy & Security", &["lock", "polkit", "privacy", "security_key"]),
];

fn group(id: &str) -> &'static str {
    if id.starts_with("plugin.") {
        return "Plugins";
    }
    GROUPS.iter().find(|g| g.1.contains(&id)).map_or("Other", |g| g.0)
}

/// The group's place: GROUPS, then "Other", then "Plugins".
fn rank(group: &str) -> usize {
    GROUPS.iter().position(|g| g.0 == group).unwrap_or(if group == "Plugins" { GROUPS.len() + 1 } else { GROUPS.len() })
}

/// The Modules page, and the pages of the modules with options.
pub fn panels(modules: &[Module], prefs: &Prefs, shortcuts: &Rc<Shortcuts>, c: &Config, e: &Edit) -> (Panel, Vec<Panel>) {
    let mut modules: Vec<&Module> = modules.iter().collect();
    // Stable: a group keeps the shell's order.
    modules.sort_by_key(|m| rank(group(m.id)));

    let list = adw::PreferencesPage::new();
    let mut panels = Vec::new();
    let mut current: Option<(&str, adw::PreferencesGroup)> = None;
    for m in modules {
        let g = group(m.id);
        if current.as_ref().map(|c| c.0) != Some(g) {
            // Titles are markup: "Sound & Media" needs escaping.
            let pg = adw::PreferencesGroup::builder().title(gtk::glib::markup_escape_text(g)).build();
            list.add(&pg);
            current = Some((g, pg));
        }
        let switch = toggle(m, shortcuts, c, e);
        current.as_ref().unwrap().1.add(&switch);
        let own = prefs.pages.iter().find(|p| p.0 == m.id).map(|p| (p.2, p.3, &p.4));
        if let Some(mut p) = page(m, &prefs.rows, own, shortcuts) {
            p.shown_by = Some(switch);
            panels.push(p);
        }
    }
    (Panel::main("modules", "Modules", "application-x-addon-symbolic", &list), panels)
}

/// The module's switch on the Modules page.
fn toggle(m: &Module, shortcuts: &Rc<Shortcuts>, c: &Config, e: &Edit) -> adw::SwitchRow {
    let on = !c.modules.disabled.iter().any(|d| d == m.id);
    let id = m.id;
    let save = set(e, move |c, on: bool| {
        c.modules.disabled.retain(|d| d != id);
        if !on {
            c.modules.disabled.push(id.to_string());
        }
    });
    let sc = shortcuts.clone();
    let row = switch_row(m.title, on, move |on| {
        save(on);
        sc.module_toggled(id, on);
    });
    row.set_subtitle(m.description);
    row.add_prefix(&gtk::Image::from_icon_name(m.icon));
    row
}

/// The module's own page, or `None` when it has no options.
/// `own`: (title, icon, page) of a page of the module's own (Background).
fn page(m: &Module, rows: &[Row], own: Option<(&str, &str, &adw::PreferencesPage)>, shortcuts: &Rc<Shortcuts>) -> Option<Panel> {
    let first = adw::PreferencesGroup::builder().description(m.description).build();
    let (title, icon, page) = match own {
        Some((title, icon, page)) => {
            page.insert(&first, 0);
            (title, icon, page.clone())
        }
        None => {
            let own_rows: Vec<Row> = rows.iter().filter(|r| r.0 == m.id && r.1 == "shell").cloned().collect();
            let keys = shortcuts.group(m.id);
            if own_rows.is_empty() && keys.is_none() {
                return None;
            }
            let page = adw::PreferencesPage::new();
            page.add(&first);
            add_groups(&page, &own_rows);
            if let Some(keys) = keys {
                page.add(&keys);
            }
            (m.title, m.icon, page)
        }
    };
    let section = if m.id.starts_with("plugin.") { Section::Plugins } else { Section::Modules };
    Some(Panel { id: format!("module:{}", m.id), title: title.into(), icon: icon.into(), section, page: page.upcast(), shown_by: None })
}

#[cfg(test)]
mod tests {
    use super::GROUPS;

    #[test]
    fn every_module_has_one_group() {
        let ids: Vec<&str> = nirikara_modules::all().iter().map(|m| m.id).collect();
        for id in &ids {
            let n = GROUPS.iter().filter(|g| g.1.contains(id)).count();
            assert_eq!(n, 1, "module {id} is in {n} groups");
        }
        for g in GROUPS {
            for id in g.1 {
                assert!(ids.contains(id), "group {} names an unknown module {id}", g.0);
            }
        }
    }
}
