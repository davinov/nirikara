//! The Keyboard tab: one row per shell action, like GNOME's Keyboard Shortcuts.
//! Click a row, then press the new keys.

use crate::binds::{self, ACTIONS};
use adw::prelude::*;
use gtk::{gdk, glib};
use niri_shell_core::prefs::Edit;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// `write`: also write the niri file (false in the gallery).
pub fn page(current: &BTreeMap<String, String>, edit: &Edit, write: bool) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let map = Rc::new(RefCell::new(current.clone()));
    let taken = if write { binds::taken() } else { BTreeMap::new() };

    let description = if !write || binds::included() {
        "niri runs these shortcuts. They work while the shell runs.".to_string()
    } else {
        format!(
            "Add this line at the end of ~/.config/niri/config.kdl, so niri reads the shortcuts:\ninclude optional=true \"{}\"",
            binds::FILE_NAME
        )
    };
    let group = adw::PreferencesGroup::builder().title("Shell Shortcuts").description(description).build();

    for &(id, title, _) in ACTIONS {
        let label = adw::ShortcutLabel::new("");
        label.set_disabled_text("Disabled");
        label.set_valign(gtk::Align::Center);
        let row = adw::ActionRow::builder().title(title).activatable(true).build();
        row.add_suffix(&label);
        let show = {
            let (label, row, taken) = (label.clone(), row.clone(), taken.clone());
            move |keys: Option<&str>, error: Option<&str>| {
                label.set_accelerator(&keys.map(accelerator).unwrap_or_default());
                let clash = keys.and_then(|k| taken.get(&binds::normalize(k)));
                row.set_subtitle(&match (error, clash) {
                    (Some(e), _) => glib::markup_escape_text(e).to_string(),
                    (None, Some(file)) => {
                        format!("Also bound in {file}. The shell's shortcut wins if its include comes last.")
                    }
                    _ => String::new(),
                });
            }
        };
        show(map.borrow().get(id).map(String::as_str), None);

        let (map, edit) = (map.clone(), edit.clone());
        row.connect_activated(move |row| {
            let (map, edit, show) = (map.clone(), edit.clone(), show.clone());
            capture(row, title, move |keys| {
                let old = map.borrow().get(id).cloned();
                match &keys {
                    Some(k) => map.borrow_mut().insert(id.to_string(), k.clone()),
                    None => map.borrow_mut().remove(id),
                };
                if write && let Err(e) = binds::write(&map.borrow()) {
                    // niri refused it: keep the old shortcut.
                    match &old {
                        Some(k) => map.borrow_mut().insert(id.to_string(), k.clone()),
                        None => map.borrow_mut().remove(id),
                    };
                    return show(old.as_deref(), Some(&format!("niri refused it: {e}")));
                }
                let all = map.borrow().clone();
                edit(&mut |c| c.keybindings = all.clone());
                show(keys.as_deref(), None);
            });
        });
        group.add(&row);
    }
    page.add(&group);
    page
}

/// Asks for a shortcut. `done(None)` disables it; Escape cancels.
fn capture(parent: &impl IsA<gtk::Widget>, title: &str, done: impl Fn(Option<String>) + 'static) {
    let status = adw::StatusPage::builder()
        .icon_name("preferences-desktop-keyboard-shortcuts-symbolic")
        .title(title)
        .description("Press the new shortcut.\nEscape cancels, Backspace disables it.")
        .build();
    let dialog = adw::Dialog::builder().title("Set Shortcut").content_width(400).child(&status).build();
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let d = dialog.clone();
    keys.connect_key_pressed(move |_, key, _, state| {
        let mods = state
            & (gdk::ModifierType::SUPER_MASK
                | gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SHIFT_MASK);
        match key {
            gdk::Key::Escape if mods.is_empty() => {
                d.close();
            }
            gdk::Key::BackSpace if mods.is_empty() => {
                d.close();
                done(None);
            }
            _ => {
                if let Some(keys) = shortcut(key, mods) {
                    d.close();
                    done(Some(keys));
                }
            }
        }
        glib::Propagation::Stop
    });
    dialog.add_controller(keys);
    dialog.present(Some(parent));
}

/// niri's spelling ("Super+Shift+V"), or `None` for a lone modifier or a plain key.
fn shortcut(key: gdk::Key, mods: gdk::ModifierType) -> Option<String> {
    let name = key.to_lower().name()?.to_string();
    let modifier = ["Shift", "Control", "Alt", "Super", "Meta", "Hyper", "ISO_Level3", "Caps_Lock"];
    if modifier.iter().any(|m| name.starts_with(m)) {
        return None;
    }
    // Without a modifier, only keys that type nothing: F1, media keys, Print…
    let special = name.starts_with("XF86")
        || name == "Print"
        || (name.starts_with('F') && name.len() > 1 && name[1..].chars().all(|c| c.is_ascii_digit()));
    if mods.is_empty() && !special {
        return None;
    }
    let mut parts = Vec::new();
    for (mask, n) in [
        (gdk::ModifierType::SUPER_MASK, "Super"),
        (gdk::ModifierType::CONTROL_MASK, "Ctrl"),
        (gdk::ModifierType::ALT_MASK, "Alt"),
        (gdk::ModifierType::SHIFT_MASK, "Shift"),
    ] {
        if mods.contains(mask) {
            parts.push(n.to_string());
        }
    }
    parts.push(name);
    let keys = parts.join("+");
    binds::valid(&keys).then_some(keys)
}

/// GTK's accelerator syntax, for the label: "Super+Shift+V" is "<Super><Shift>v".
fn accelerator(keys: &str) -> String {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    let mods: String = parts
        .iter()
        .map(|m| match m.to_lowercase().as_str() {
            "ctrl" | "control" => "<Control>".to_string(),
            "mod" | "win" => "<Super>".to_string(),
            other => format!("<{}{}>", other[..1].to_uppercase(), &other[1..]),
        })
        .collect();
    let key = if key.chars().count() == 1 { key.to_lowercase() } else { key.to_string() };
    mods + &key
}
