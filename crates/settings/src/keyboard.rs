//! Shortcuts: one row per shell action, like GNOME's Keyboard Shortcuts, on the
//! Keyboard page and on the page of the module that owns the action.

use crate::binds::{self, ACTIONS};
use adw::prelude::*;
use gtk::{gdk, glib};
use nirikara_config::Config;
use nirikara_core::prefs::Edit;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The shortcuts, shared by the Keyboard page and the module pages: a change
/// in one row shows in every row of the same action.
pub struct Shortcuts {
    map: RefCell<BTreeMap<String, String>>,
    /// Modules that are off: their keys are left out of the niri file.
    disabled: RefCell<Vec<String>>,
    edit: Edit,
    /// Also write the niri file (false in the gallery).
    write: bool,
    taken: BTreeMap<String, String>,
    rows: RefCell<Vec<(&'static str, adw::ActionRow, adw::ShortcutLabel, gtk::Button)>>,
}

impl Shortcuts {
    pub fn new(c: &Config, edit: &Edit, write: bool) -> Rc<Self> {
        let this = Rc::new(Self {
            map: RefCell::new(c.keybindings.clone()),
            disabled: RefCell::new(c.modules.disabled.clone()),
            edit: edit.clone(),
            write,
            taken: if write { binds::taken() } else { BTreeMap::new() },
            rows: RefCell::new(Vec::new()),
        });
        // Writes the defaults the first time, and frees the keys of modules that
        // were turned off before the file knew about them.
        if write
            && (binds::included() || binds::path().exists())
            && let Err(e) = this.save()
        {
            eprintln!("shortcuts: {e}");
        }
        this
    }

    fn save(&self) -> Result<(), String> {
        binds::write(&self.map.borrow(), &self.disabled.borrow())
    }

    /// A row for action `id`. Click it, then press the new keys.
    fn row(self: &Rc<Self>, id: &'static str, title: &'static str) -> adw::ActionRow {
        let label = adw::ShortcutLabel::new("");
        label.set_disabled_text("Disabled");
        label.set_valign(gtk::Align::Center);
        let row = adw::ActionRow::builder().title(title).activatable(true).build();
        let reset = gtk::Button::builder().icon_name("edit-undo-symbolic").tooltip_text("Reset to Default").valign(gtk::Align::Center).css_classes(["flat", "circular"]).build();
        nirikara_core::widgets::name(&reset, "Reset to Default");
        row.add_suffix(&reset);
        row.add_suffix(&label);
        // Weak: the rows are kept in self, so a strong link would never be freed.
        let this = Rc::downgrade(self);
        let t = this.clone();
        reset.connect_clicked(move |_| {
            if let Some(this) = t.upgrade() {
                this.set(id, None);
            }
        });
        row.connect_activated(move |row| {
            let this = this.clone();
            // None from the dialog turns it off: an empty string, not the default.
            capture(row, title, move |keys| {
                if let Some(this) = this.upgrade() {
                    this.set(id, Some(keys.unwrap_or_default()));
                }
            });
        });
        self.rows.borrow_mut().push((id, row.clone(), label, reset));
        self.show(id, None);
        row
    }

    /// `None` goes back to the default; `Some("")` turns the shortcut off.
    fn set(&self, id: &str, keys: Option<String>) {
        let old = self.map.borrow().get(id).cloned();
        let put = |k: &Option<String>| match k {
            Some(k) => self.map.borrow_mut().insert(id.to_string(), k.clone()),
            None => self.map.borrow_mut().remove(id),
        };
        put(&keys);
        if self.write
            && let Err(e) = self.save()
        {
            // niri refused it: keep the old shortcut.
            put(&old);
            return self.show(id, Some(&format!("niri refused it: {e}")));
        }
        let all = self.map.borrow().clone();
        (self.edit)(&mut |c| c.keybindings = all.clone());
        self.show(id, None);
    }

    /// The module was turned on or off: its keys are bound or freed.
    pub fn module_toggled(&self, module: &str, on: bool) {
        self.disabled.borrow_mut().retain(|d| d != module);
        if !on {
            self.disabled.borrow_mut().push(module.to_string());
        }
        if self.write
            && let Err(e) = self.save()
        {
            eprintln!("shortcuts: {e}");
        }
        for (id, _, m, _, _) in ACTIONS {
            if *m == Some(module) {
                self.show(id, None);
            }
        }
    }

    /// Refreshes every row of action `id`.
    fn show(&self, id: &str, error: Option<&str>) {
        let keys = binds::keys(&self.map.borrow(), id);
        let action = ACTIONS.iter().find(|a| a.0 == id);
        let module = action.and_then(|a| a.2);
        let changed = self.map.borrow().get(id).is_some_and(|k| Some(k.as_str()) != action.map(|a| a.3));
        let off = module.is_some_and(|m| self.disabled.borrow().iter().any(|d| d == m));
        let clash = keys.as_deref().and_then(|k| self.taken.get(&binds::normalize(k)));
        let subtitle = match (error, off, clash) {
            (Some(e), _, _) => glib::markup_escape_text(e).to_string(),
            (None, true, _) => "Module is off".to_string(),
            (None, false, Some(file)) => {
                format!("Also bound in {file}. The shell's shortcut wins if its include comes last.")
            }
            _ => String::new(),
        };
        for (_, row, label, reset) in self.rows.borrow().iter().filter(|r| r.0 == id) {
            reset.set_visible(changed);
            label.set_accelerator(&keys.as_deref().map(accelerator).unwrap_or_default());
            label.set_sensitive(!off);
            row.set_subtitle(&subtitle);
        }
    }

    /// The Keyboard page: the shell's own actions, then the modules'.
    pub fn page(self: &Rc<Self>) -> adw::PreferencesPage {
        let page = adw::PreferencesPage::new();
        let description = if !self.write || binds::included() {
            "niri runs these shortcuts. They work while the shell runs.".to_string()
        } else {
            format!(
                "Add this line at the end of ~/.config/niri/config.kdl, so niri reads the shortcuts:\ninclude optional=true \"{}\"",
                binds::FILE_NAME
            )
        };
        let shell = adw::PreferencesGroup::builder().title("Shell").description(description).build();
        let modules = adw::PreferencesGroup::builder().title("Modules").build();
        let media = adw::PreferencesGroup::builder().title("Media Keys").build();
        for &(id, title, module, default, _) in ACTIONS {
            let group = if binds::is_media_key(default) {
                &media
            } else if module.is_some() {
                &modules
            } else {
                &shell
            };
            group.add(&self.row(id, title));
        }
        page.add(&shell);
        page.add(&modules);
        page.add(&media);
        page
    }

    /// The module's shortcuts, for its own page. `None` if it has none.
    pub fn group(self: &Rc<Self>, module: &str) -> Option<adw::PreferencesGroup> {
        let mine: Vec<_> = ACTIONS.iter().filter(|a| a.2 == Some(module)).collect();
        if mine.is_empty() {
            return None;
        }
        let title = if mine.len() > 1 { "Shortcuts" } else { "Shortcut" };
        let group = adw::PreferencesGroup::builder().title(title).build();
        for &&(id, title, _, _, _) in &mine {
            group.add(&self.row(id, title));
        }
        Some(group)
    }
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
    // niri writes "Space" or "V"; GTK knows them as "space" and "v".
    let lower = key.chars().count() == 1 || gdk::Key::from_name(key).is_none();
    let key = if lower { key.to_lowercase() } else { key.to_string() };
    mods + &key
}

#[cfg(test)]
mod tests {
    #[test]
    fn accelerators_use_gtk_key_names() {
        assert_eq!(super::accelerator("Super+Space"), "<Super>space");
        assert_eq!(super::accelerator("Mod+Shift+V"), "<Super><Shift>v");
        assert_eq!(super::accelerator("Super+F1"), "<Super>F1");
        assert_eq!(super::accelerator("Print"), "Print");
    }
}
