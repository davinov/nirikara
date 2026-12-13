//! Background tab, generative mode: the colors, a few presets, the speed and the swirl.

use super::prefs::hex;
use adw::prelude::*;
use gtk::gdk;
use niri_shell_config::Generative;
use niri_shell_core::prefs::{Edit, set, spin_row};
use std::cell::RefCell;
use std::rc::Rc;

const PRESETS: &[(&str, &[&str])] = &[
    ("Amber", &["#f8c825", "#f77f0c", "#e3242b", "#c051c8", "#3d82e0"]),
    ("Amber Dark", &["#c64fcf", "#d51a25", "#2a3fb5", "#6a2ca0", "#2f6ee0"]),
    ("Lagoon", &["#0b3d91", "#1f7a8c", "#4fd1c5", "#2b6cb0", "#9be7ff"]),
    ("Moss", &["#1b4332", "#2d6a4f", "#95d5b2", "#40916c", "#e9c46a"]),
    // Dark blues, like GNOME's default dark wallpapers.
    ("Night", &["#0b1a3a", "#1a5fb4", "#12305f", "#3584e4", "#241f31"]),
    ("Indigo", &["#2e1a6b", "#5b3fd6", "#8f5bd8", "#3a2a9e", "#c061cb"]),
];
const MIN_COLORS: usize = 2;
const MAX_COLORS: usize = 6;

pub fn group(g: &Generative, e: &Edit) -> adw::PreferencesGroup {
    let colors = Rc::new(RefCell::new(g.colors.clone()));
    let save = Rc::new(set(e, |c, v: Vec<String>| c.background.generative.colors = v));

    let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
    names.push("Custom");
    let preset = adw::ComboRow::builder().title("Preset").model(&gtk::StringList::new(&names)).build();
    let swatches = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    let row = adw::ActionRow::builder().title("Colors").build();
    row.add_suffix(&swatches);

    // Shows the colors as buttons, and the preset they match.
    type Show = Rc<dyn Fn()>;
    let show: Rc<RefCell<Option<Show>>> = Rc::default();
    let changed = {
        let (colors, save, show) = (colors.clone(), save.clone(), show.clone());
        Rc::new(move || {
            save(colors.borrow().clone());
            if let Some(f) = show.borrow().clone() {
                f();
            }
        })
    };
    let s: Show = {
        let (colors, swatches, preset, changed) = (colors.clone(), swatches.clone(), preset.clone(), changed.clone());
        Rc::new(move || {
            niri_shell_core::widgets::clear(&swatches);
            let list = colors.borrow().clone();
            for (i, c) in list.iter().enumerate() {
                let button = gtk::ColorDialogButton::builder()
                    .dialog(&gtk::ColorDialog::builder().with_alpha(false).build())
                    .rgba(&gdk::RGBA::parse(c.as_str()).unwrap_or(gdk::RGBA::BLACK))
                    .build();
                let (colors, changed) = (colors.clone(), changed.clone());
                button.connect_rgba_notify(move |b| {
                    if let Some(slot) = colors.borrow_mut().get_mut(i) {
                        *slot = hex(&b.rgba());
                    }
                    changed();
                });
                swatches.append(&button);
            }
            let less = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text("One Color Less").build();
            let more = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("One Color More").build();
            for b in [&less, &more] {
                b.add_css_class("flat");
                b.add_css_class("circular");
                swatches.append(b);
            }
            less.set_sensitive(list.len() > MIN_COLORS);
            more.set_sensitive(list.len() < MAX_COLORS);
            let (c, ch) = (colors.clone(), changed.clone());
            less.connect_clicked(move |_| {
                c.borrow_mut().pop();
                ch();
            });
            let (c, ch) = (colors.clone(), changed.clone());
            more.connect_clicked(move |_| {
                let last = c.borrow().last().cloned().unwrap_or_else(|| "#808080".into());
                c.borrow_mut().push(last);
                ch();
            });
            let index = PRESETS.iter().position(|(_, p)| p.iter().eq(list.iter())).unwrap_or(PRESETS.len());
            if preset.selected() as usize != index {
                preset.set_selected(index as u32);
            }
        })
    };
    show.replace(Some(s.clone()));
    s();

    preset.connect_selected_notify(move |r| {
        let Some((_, p)) = PRESETS.get(r.selected() as usize) else { return };
        if !p.iter().eq(colors.borrow().iter()) {
            colors.replace(p.iter().map(|c| c.to_string()).collect());
            changed();
        }
    });

    let speed = spin_row("Speed", 0.0, 5.0, 0.25, g.speed, set(e, |c, v: f64| c.background.generative.speed = v));
    speed.set_subtitle("0 stands still");
    speed.set_digits(2);
    let swirl = spin_row("Swirl", 0.0, 2.0, 0.1, g.swirl, set(e, |c, v: f64| c.background.generative.swirl = v));
    swirl.set_subtitle("Waves and the fold; 0 is flat");
    swirl.set_digits(1);

    let group = adw::PreferencesGroup::builder()
        .title("Generative")
        .description("Soft colors that drift slowly, like GNOME's amber wallpaper")
        .build();
    for w in [preset.upcast_ref::<gtk::Widget>(), row.upcast_ref(), speed.upcast_ref(), swirl.upcast_ref()] {
        group.add(w);
    }
    group
}
