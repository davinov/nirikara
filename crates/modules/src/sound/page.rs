//! Sound sub-page: pick the output and the input. A Bluetooth device also gets
//! its profile, which sets the codec (A2DP with SBC, AAC, LDAC…) or the headset mode.
//! Below the outputs, each app that plays sound gets its own volume slider.

use super::Audio;
use super::devices::{AudioDevice, Card};
use super::streams::Stream;
use adw::prelude::*;
use nirikara_core::widgets;
use nirikara_core::widgets::slider::Slider;
use std::cell::RefCell;
use std::rc::Rc;

pub fn page(audio: &Rc<Audio>, back: impl Fn() + 'static) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Sound", back, None));
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(560)
            .child(&content)
            .build(),
    );

    // Outputs, then apps, then inputs: the devices are rebuilt on their own.
    let column = || gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    let (outputs, inputs) = (column(), column());
    content.append(&outputs);
    content.append(&apps(audio));
    content.append(&inputs);

    let a = audio.clone();
    audio.devices.subscribe(move |d| {
        for b in [&outputs, &inputs] {
            while let Some(child) = b.first_child() {
                b.remove(&child);
            }
        }
        let (set_out, set_in) = (a.clone(), a.clone());
        section(&outputs, "Output", &d.outputs, &d.default_output, move |n| set_out.set_output(n));
        for card in &d.cards {
            outputs.append(&profile_row(&a, card));
        }
        section(&inputs, "Input", &d.inputs, &d.default_input, move |n| set_in.set_input(n));
    });
    page
}

/// "Applications": one volume slider per app that plays sound. Hidden when none does.
fn apps(audio: &Rc<Audio>) -> gtk::Box {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    root.append(
        &gtk::Label::builder().label("Applications").css_classes(["heading"]).xalign(0.0).margin_top(4).build(),
    );
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    root.append(&list);

    // The rows are rebuilt only when apps come or go, so a slider is not
    // replaced while the user drags it.
    let rows: RefCell<Vec<(Stream, Slider)>> = RefCell::default();
    let (a, r) = (audio.clone(), root.clone());
    audio.streams.subscribe(move |streams| {
        r.set_visible(!streams.is_empty());
        let same = |s: &Stream, o: &Stream| (s.index, &s.name, &s.icon) == (o.index, &o.name, &o.icon);
        let mut rows = rows.borrow_mut();
        if rows.len() != streams.len() || rows.iter().zip(streams).any(|((o, _), s)| !same(o, s)) {
            list.remove_all();
            *rows = streams.iter().map(|s| (s.clone(), app_row(&a, &list, s))).collect();
        }
        for ((old, slider), s) in rows.iter_mut().zip(streams) {
            show(slider, s);
            *old = s.clone();
        }
    });
    root
}

/// App icon, then the name above a slider. The slider's button mutes the app.
fn app_row(audio: &Rc<Audio>, list: &gtk::ListBox, s: &Stream) -> Slider {
    let slider = Slider::new("audio-volume-high-symbolic", &format!("{} volume", s.name));
    widgets::name(&slider.icon, &format!("Mute {}", s.name));
    let (a, index) = (audio.clone(), s.index);
    slider.on_change(move |v| a.set_stream_volume(index, v));
    let a = audio.clone();
    slider.icon.connect_clicked(move |_| a.toggle_stream_mute(index));
    let icon = gtk::Image::builder().icon_name(&s.icon).pixel_size(32).valign(gtk::Align::Center).build();
    let name = gtk::Label::builder()
        .label(&s.name)
        .xalign(0.0)
        .margin_start(6)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    column.append(&name);
    column.append(&slider.root);
    let row = gtk::Box::builder()
        .spacing(10)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(12)
        .margin_end(12)
        .build();
    row.append(&icon);
    row.append(&column);
    list.append(&gtk::ListBoxRow::builder().activatable(false).child(&row).build());
    slider
}

/// The button shows the muted icon when the app is muted.
fn show(slider: &Slider, s: &Stream) {
    let icon = if s.muted { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" };
    slider.icon.set_icon_name(icon);
    let pressed = if s.muted { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
    slider.icon.update_state(&[gtk::accessible::State::Pressed(pressed)]);
    slider.set(s.volume);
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
