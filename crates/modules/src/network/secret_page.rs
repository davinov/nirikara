//! The Wi-Fi and VPN password prompt: an island page, modal while it shows.

use super::agent::Agent;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub fn build(agent: &Rc<Agent>) -> nirikara_core::module::Page {
    let icon = gtk::Image::builder().pixel_size(40).valign(gtk::Align::Start).build();
    let title = gtk::Label::builder().xalign(0.0).css_classes(["title-4"]).build();
    let message = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(40).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
    text.append(&title);
    text.append(&message);
    let head = gtk::Box::builder().spacing(14).build();
    head.append(&icon);
    head.append(&text);

    // One entry per field, made again for each request.
    let fields = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
    let entries: Rc<RefCell<Vec<(gtk::Editable, bool)>>> = Rc::default();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::builder().label("Connect").css_classes(["suggested-action"]).build();
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    buttons.append(&cancel);
    buttons.append(&ok);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .width_request(380)
        .css_classes(["island-page", "panel", "network-secrets"])
        .build();
    root.append(&head);
    root.append(&fields);
    root.append(&buttons);

    // Connect is off until the secrets can be right (WPA: 8 characters at least).
    let check = {
        let (a, e, ok) = (agent.clone(), entries.clone(), ok.clone());
        move || {
            let min = a.view.get().map_or(0, |v| v.min_len);
            ok.set_sensitive(e.borrow().iter().all(|(e, secret)| !secret || e.text().chars().count() >= min));
        }
    };

    let send = {
        let (a, e, ok) = (agent.clone(), entries.clone(), ok.clone());
        move || {
            if !ok.is_sensitive() {
                return;
            }
            let values = e.borrow().iter().map(|(e, _)| e.text().to_string()).collect();
            // The secrets do not stay in the fields.
            e.borrow().iter().for_each(|(e, _)| e.set_text(""));
            a.answer(values);
        }
    };
    let s = send.clone();
    ok.connect_clicked(move |_| s());
    let a = agent.clone();
    cancel.connect_clicked(move |_| a.cancel());

    // Focus the first empty entry.
    let focus = {
        let e = entries.clone();
        move || {
            let e = e.borrow();
            if let Some((entry, _)) = e.iter().find(|(e, _)| e.text().is_empty()).or(e.first()) {
                entry.grab_focus();
            }
        }
    };

    let (e, f) = (entries.clone(), focus.clone());
    agent.view.subscribe(move |v| {
        let Some(v) = v else { return };
        icon.set_icon_name(Some(v.icon));
        title.set_label(&v.title);
        message.set_label(&v.message);
        while let Some(c) = fields.first_child() {
            fields.remove(&c);
        }
        let made: Vec<(gtk::Editable, bool)> = v
            .fields
            .iter()
            .map(|field| {
                let entry: gtk::Editable = if field.secret {
                    gtk::PasswordEntry::builder().placeholder_text(&field.label).show_peek_icon(true).build().upcast()
                } else {
                    gtk::Entry::builder().placeholder_text(&field.label).build().upcast()
                };
                entry.set_text(&field.value);
                fields.append(&entry);
                (entry, field.secret)
            })
            .collect();
        // Enter goes to the next entry, and sends from the last one.
        for (i, (entry, _)) in made.iter().enumerate() {
            let c = check.clone();
            entry.connect_changed(move |_| c());
            let next = made.get(i + 1).map(|(e, _)| e.clone());
            let s = send.clone();
            let activate = move || match &next {
                Some(n) => drop(n.grab_focus()),
                None => s(),
            };
            match entry.downcast_ref::<gtk::PasswordEntry>() {
                Some(p) => drop(p.connect_activate(move |_| activate())),
                None => drop(entry.downcast_ref::<gtk::Entry>().unwrap().connect_activate(move |_| activate())),
            }
        }
        *e.borrow_mut() = made;
        check();
        f();
    });

    let a = agent.clone();
    nirikara_core::module::Page {
        widget: root.upcast(),
        on_show: Some(Box::new(focus)),
        // Escape, or anything else that closes the page, cancels the request.
        on_hide: Some(Box::new(move || a.cancel())),
    }
}
