//! The prompt: an island page, modal while it shows.

use super::agent::{Agent, View};
use gtk::prelude::*;
use std::rc::Rc;

pub fn build(agent: &Rc<Agent>) -> niri_shell_core::module::Page {
    let icon = gtk::Image::builder().pixel_size(40).valign(gtk::Align::Start).build();
    let title = gtk::Label::builder().label("Authentication Required").xalign(0.0).css_classes(["title"]).build();
    let message = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(40).build();
    let user = gtk::Label::builder().xalign(0.0).css_classes(["dim-label"]).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
    [&title, &message, &user].into_iter().for_each(|w| text.append(w));
    let head = gtk::Box::builder().spacing(14).build();
    head.append(&icon);
    head.append(&text);

    let info = gtk::Label::builder().xalign(0.0).wrap(true).build();
    let entry = gtk::Entry::builder().input_purpose(gtk::InputPurpose::Password).build();
    let error = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["error"]).build();
    let cancel = gtk::Button::with_label("Cancel");
    let ok = gtk::Button::builder().label("Authenticate").css_classes(["suggested-action"]).build();
    let spinner = gtk::Spinner::new();
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    buttons.append(&cancel);
    buttons.append(&ok);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .width_request(380)
        .css_classes(["island-page", "panel", "polkit"])
        .build();
    [
        head.upcast_ref::<gtk::Widget>(),
        info.upcast_ref(),
        entry.upcast_ref(),
        spinner.upcast_ref(),
        error.upcast_ref(),
        buttons.upcast_ref(),
    ]
    .into_iter()
    .for_each(|w| root.append(w));

    let send = {
        let (a, e) = (agent.clone(), entry.clone());
        move || {
            a.answer(&e.text());
            // The password does not stay in the field.
            e.set_text("");
        }
    };
    let s = send.clone();
    entry.connect_activate(move |_| s());
    ok.connect_clicked(move |_| send());
    let a = agent.clone();
    cancel.connect_clicked(move |_| a.cancel());

    let e = entry.clone();
    agent.view.subscribe(move |v| {
        let Some(v) = v else { return };
        let View { message: m, icon: i, user: u, conv } = v;
        let (n, r, busy) = (&conv.info, &conv.error, &conv.busy);
        icon.set_icon_name(Some(if i.is_empty() { "dialog-password-symbolic" } else { i }));
        message.set_label(m);
        user.set_label(&format!("Authenticate as {u}"));
        info.set_label(n);
        info.set_visible(!n.is_empty());
        error.set_label(r);
        error.set_visible(!r.is_empty());
        spinner.set_visible(*busy);
        spinner.set_spinning(*busy);
        e.set_visible(conv.prompt.is_some());
        ok.set_sensitive(conv.prompt.is_some());
        if let Some((_, echo)) = &conv.prompt {
            e.set_placeholder_text(conv.label());
            e.set_visibility(*echo);
            e.grab_focus();
        }
    });

    let e = entry.clone();
    let a = agent.clone();
    niri_shell_core::module::Page {
        widget: root.upcast(),
        on_show: Some(Box::new(move || {
            e.grab_focus();
        })),
        // Escape, or anything else that closes the page, cancels the request.
        on_hide: Some(Box::new(move || a.cancel())),
    }
}
