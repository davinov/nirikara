//! The Wi-Fi password prompt: an island page, modal while it shows.

use super::agent::Agent;
use gtk::prelude::*;
use std::rc::Rc;

pub fn build(agent: &Rc<Agent>) -> nirikara_core::module::Page {
    let icon =
        gtk::Image::builder().icon_name("network-wireless-symbolic").pixel_size(40).valign(gtk::Align::Start).build();
    let title = gtk::Label::builder().label("Wi-Fi Password").xalign(0.0).css_classes(["title-4"]).build();
    let message = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(40).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
    text.append(&title);
    text.append(&message);
    let head = gtk::Box::builder().spacing(14).build();
    head.append(&icon);
    head.append(&text);

    let identity = gtk::Entry::builder().placeholder_text("User name").build();
    let password = gtk::PasswordEntry::builder().placeholder_text("Password").show_peek_icon(true).build();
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
    root.append(&identity);
    root.append(&password);
    root.append(&buttons);

    // Connect is off until the password can be right (WPA: 8 characters at least).
    let check = {
        let (a, p, ok) = (agent.clone(), password.clone(), ok.clone());
        move || {
            let min = a.view.get().map_or(1, |v| v.min_len);
            ok.set_sensitive(p.text().chars().count() >= min);
        }
    };
    let c = check.clone();
    password.connect_changed(move |_| c());

    let send = {
        let (a, i, p, ok) = (agent.clone(), identity.clone(), password.clone(), ok.clone());
        move || {
            if !ok.is_sensitive() {
                return;
            }
            a.answer(&i.text(), &p.text());
            // The password does not stay in the field.
            p.set_text("");
        }
    };
    let s = send.clone();
    password.connect_activate(move |_| s());
    let p = password.clone();
    identity.connect_activate(move |_| {
        p.grab_focus();
    });
    ok.connect_clicked(move |_| send());
    let a = agent.clone();
    cancel.connect_clicked(move |_| a.cancel());

    let (i, p) = (identity.clone(), password.clone());
    agent.view.subscribe(move |v| {
        let Some(v) = v else { return };
        message.set_label(&format!("Enter the password for “{}”.", v.name));
        i.set_text("");
        i.set_visible(v.ask_identity);
        p.set_text("");
        check();
        if v.ask_identity {
            i.grab_focus()
        } else {
            p.grab_focus()
        };
    });

    let a = agent.clone();
    nirikara_core::module::Page {
        widget: root.upcast(),
        on_show: Some(Box::new(move || {
            if WidgetExt::is_visible(&identity) {
                identity.grab_focus()
            } else {
                password.grab_focus()
            };
        })),
        // Escape, or anything else that closes the page, cancels the request.
        on_hide: Some(Box::new(move || a.cancel())),
    }
}
