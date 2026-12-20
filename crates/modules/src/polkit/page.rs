//! The prompt: an island page, modal while it shows.

use super::agent::{Agent, View};
use gtk::prelude::*;
use std::rc::Rc;

pub fn build(agent: &Rc<Agent>) -> nirikara_core::module::Page {
    let icon = gtk::Image::builder().pixel_size(40).valign(gtk::Align::Start).build();
    let title = gtk::Label::builder().label("Authentication Required").xalign(0.0).css_classes(["title-4"]).build();
    let message = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(40).build();
    let user = gtk::Label::builder().xalign(0.0).css_classes(["dim-label"]).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
    [&title, &message, &user].into_iter().for_each(|w| text.append(w));
    let head = gtk::Box::builder().spacing(14).build();
    head.append(&icon);
    head.append(&text);

    let info = gtk::Label::builder().xalign(0.0).wrap(true).build();
    // A password goes in a PasswordEntry: GTK keeps its text in locked memory.
    // A question whose answer may show (a user name) goes in a plain entry.
    let entry = gtk::PasswordEntry::new();
    let plain = gtk::Entry::new();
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
        plain.upcast_ref(),
        spinner.upcast_ref(),
        error.upcast_ref(),
        buttons.upcast_ref(),
    ]
    .into_iter()
    .for_each(|w| root.append(w));

    let send = {
        let (a, e, p) = (agent.clone(), entry.clone(), plain.clone());
        move || {
            let field: &gtk::Editable = if p.get_visible() { p.upcast_ref() } else { e.upcast_ref() };
            a.answer(&field.text());
            // The password does not stay in the field.
            field.set_text("");
        }
    };
    let s = send.clone();
    entry.connect_activate(move |_| s());
    let s = send.clone();
    plain.connect_activate(move |_| s());
    ok.connect_clicked(move |_| send());
    let a = agent.clone();
    cancel.connect_clicked(move |_| a.cancel());

    let (e, p) = (entry.clone(), plain.clone());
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
        let echo = conv.prompt.as_ref().map(|(_, echo)| *echo);
        e.set_visible(echo == Some(false));
        p.set_visible(echo == Some(true));
        ok.set_sensitive(echo.is_some());
        let field: &gtk::Widget = if echo == Some(true) { p.upcast_ref() } else { e.upcast_ref() };
        if echo.is_some() {
            e.set_placeholder_text(conv.label());
            p.set_placeholder_text(conv.label());
            field.grab_focus();
        }
    });

    let a = agent.clone();
    nirikara_core::module::Page {
        widget: root.upcast(),
        on_show: Some(Box::new(move || {
            [entry.upcast_ref::<gtk::Widget>(), plain.upcast_ref()].into_iter().find(|w| w.get_visible()).map(|w| w.grab_focus());
        })),
        // Escape, or anything else that closes the page, cancels the request.
        on_hide: Some(Box::new(move || a.cancel())),
    }
}
