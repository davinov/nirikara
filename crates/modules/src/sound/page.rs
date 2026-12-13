//! Sound sub-page: pick the output and the input. A Bluetooth device also gets
//! its profile, which sets the codec (A2DP with SBC, AAC, LDAC…) or the headset mode.

use super::Audio;
use super::devices::{AudioDevice, Card};
use adw::prelude::*;
use niri_shell_core::widgets;
use std::rc::Rc;

pub fn page(audio: &Rc<Audio>, back: impl Fn() + 'static) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Sound", back, None));
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(400)
            .child(&content)
            .build(),
    );

    let a = audio.clone();
    audio.devices.subscribe(move |d| {
        while let Some(child) = content.first_child() {
            content.remove(&child);
        }
        let (set_out, set_in) = (a.clone(), a.clone());
        section(&content, "Output", &d.outputs, &d.default_output, move |n| set_out.set_output(n));
        for card in &d.cards {
            content.append(&profile_row(&a, card));
        }
        section(&content, "Input", &d.inputs, &d.default_input, move |n| set_in.set_input(n));
    });
    page
}

fn section(
    content: &gtk::Box,
    title: &str,
    devices: &[AudioDevice],
    default: &str,
    choose: impl Fn(&str) + Clone + 'static,
) {
    if devices.is_empty() {
        return;
    }
    content.append(&gtk::Label::builder().label(title).css_classes(["heading"]).xalign(0.0).margin_top(4).build());
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    for d in devices {
        let row = adw::ActionRow::builder()
            .title(gtk::glib::markup_escape_text(&d.title))
            .subtitle(gtk::glib::markup_escape_text(&d.subtitle))
            .activatable(true)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name(&format!("{}-symbolic", d.icon)));
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.set_visible(d.name == default);
        row.add_suffix(&check);
        let (choose, name) = (choose.clone(), d.name.clone());
        row.connect_activated(move |_| choose(&name));
        list.append(&row);
    }
    content.append(&list);
}

/// A Bluetooth device's profile, as a drop-down under the outputs.
fn profile_row(audio: &Rc<Audio>, card: &Card) -> gtk::ListBox {
    let names: Vec<&str> = card.profiles.iter().map(|p| p.1.as_str()).collect();
    let row = adw::ComboRow::builder()
        .title(gtk::glib::markup_escape_text(&card.title))
        .subtitle("Profile and codec")
        .model(&gtk::StringList::new(&names))
        .build();
    if let Some(i) = card.profiles.iter().position(|p| p.0 == card.active) {
        row.set_selected(i as u32);
    }
    let (a, card_name, profiles) = (audio.clone(), card.name.clone(), card.profiles.clone());
    row.connect_selected_notify(move |r| {
        if let Some((name, _)) = profiles.get(r.selected() as usize) {
            a.set_profile(&card_name, name);
        }
    });
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.append(&row);
    list
}
