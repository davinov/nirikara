//! Keyboard layout: a short label in the island, like "EN". A click switches
//! to the next layout. niri owns the layouts: the shell only reads them.

use gtk::prelude::*;
use niri_ipc::{Action, KeyboardLayouts, LayoutSwitchTarget};
use nirikara_core::knobs::spin;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "keyboard", title: "Keyboard Layout", icon: "preferences-desktop-locale-symbolic", description: "The keyboard layout in the island, when niri has more than one. A click switches it.", start, prefs: |_| {} };

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    if nirikara_core::is_fake() {
        gallery(shell, reg);
    }
    // Its own click zone: a click switches the layout, it does not open quick settings.
    reg.status_zone(None, |ctx| {
        let button = gtk::Button::builder().css_classes(["flat"]).build();
        let niri = ctx.shell.niri.clone();
        button.connect_clicked(move |_| {
            if nirikara_core::is_fake() {
                // No niri in the gallery: switch the fake state.
                let mut s = niri.state.get();
                if let Some(k) = &mut s.keyboard {
                    k.current_idx = ((k.current_idx as usize + 1) % k.names.len()) as u8;
                }
                return niri.state.set(s);
            }
            niri.action(Action::SwitchLayout { layout: LayoutSwitchTarget::Next });
        });
        let b = button.clone();
        ctx.shell.niri.state.subscribe(move |s| {
            let current = s.keyboard.as_ref().filter(|k| k.names.len() > 1).and_then(|k| k.names.get(k.current_idx as usize));
            b.set_visible(current.is_some());
            if let Some(name) = current {
                b.set_label(&label(name));
                b.set_tooltip_text(Some(name));
                // The full name: set_label made "EN" the name, through labelled-by.
                b.reset_relation(gtk::AccessibleRelation::LabelledBy);
                nirikara_core::widgets::name(&b, name);
            }
        });
        button.upcast()
    });
}

/// "English (US)" → "EN".
// shortcut: two layouts with the same first letters ("English (US)", "English (UK)") get the same label; the tooltip has the full name.
fn label(name: &str) -> String {
    name.chars().filter(|c| c.is_alphabetic()).take(2).collect::<String>().to_uppercase()
}

/// Gallery: a number of fake layouts. One layout hides the label.
fn gallery(shell: &Rc<Shell>, reg: &mut Registry) {
    const NAMES: [&str; 3] = ["English (US)", "French", "German"];
    let niri = shell.niri.state.clone();
    let set = move |n: usize| {
        let mut s = niri.get();
        s.keyboard = (n > 0).then(|| KeyboardLayouts { names: NAMES[..n].iter().map(|n| n.to_string()).collect(), current_idx: 0 });
        niri.update(s);
    };
    set(2);
    let row = spin("Keyboard Layouts", 0.0, NAMES.len() as f64, 1.0, 2.0, move |v| set(v as usize));
    reg.gallery_row("hardware", "", &row);
}

#[cfg(test)]
mod tests {
    #[test]
    fn label_is_two_upper_letters() {
        assert_eq!(super::label("English (US)"), "EN");
        assert_eq!(super::label("french"), "FR");
        // Non-letters are skipped, and letters outside ASCII work.
        assert_eq!(super::label("(US) intl"), "US");
        assert_eq!(super::label("Ελληνικά"), "ΕΛ");
        assert_eq!(super::label("1"), "");
    }
}
