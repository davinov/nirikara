//! A notification card, used by the popup and the notification list.

use super::{DISMISSED, Notification, Notifications};
use gtk::prelude::*;
use std::rc::Rc;

/// A label's line limit counts per paragraph. Line separators keep the
/// breaks but make one paragraph, so the limit holds for the whole text.
fn one_paragraph(text: &str) -> String {
    text.replace("\r\n", "\n").replace(['\r', '\n'], "\u{2028}")
}

/// Plain text if the body markup is invalid (apps send all kinds of HTML).
fn set_body(label: &gtk::Label, body: &str) {
    let body = &one_paragraph(body);
    if gtk::pango::parse_markup(body, '\0').is_ok() {
        label.set_markup(body);
    } else {
        label.set_text(body);
    }
}

/// The action key of the freedesktop inline-reply convention.
const REPLY: &str = "inline-reply";

/// A text field and a send button. The label is the app's hint, like "Reply".
fn reply_row(label: &str, id: u32, svc: &Rc<Notifications>) -> (gtk::Widget, gtk::Entry) {
    let entry = gtk::Entry::builder().placeholder_text(label).hexpand(true).build();
    nirikara_core::widgets::name(&entry, label);
    let send = gtk::Button::builder()
        .icon_name("mail-send-symbolic")
        .css_classes(["suggested-action", "circular"])
        .sensitive(false)
        .build();
    nirikara_core::widgets::name(&send, "Send");
    // Weak: the button's handler holds the entry, so a strong one here would be a cycle.
    let weak = send.downgrade();
    entry.connect_changed(move |en| {
        if let Some(send) = weak.upgrade() {
            send.set_sensitive(!en.text().trim().is_empty());
        }
    });
    let svc = svc.clone();
    let submit = move |en: &gtk::Entry| {
        if !en.text().trim().is_empty() {
            svc.reply(id, &en.text());
        }
    };
    let s = submit.clone();
    entry.connect_activate(move |en| s(en));
    let en = entry.clone();
    send.connect_clicked(move |_| submit(&en));
    let row = gtk::Box::builder().spacing(6).build();
    row.append(&entry);
    row.append(&send);
    (row.upcast(), entry)
}

pub fn card(n: &Notification, svc: &Rc<Notifications>) -> gtk::Widget {
    let app_icon = match &n.app_icon {
        Some(icon) => gtk::Image::from_gicon(icon),
        None => gtk::Image::from_icon_name("preferences-system-notifications-symbolic"),
    };
    let time = n.time.format("%H:%M").map(|t| t.to_string()).unwrap_or_default();
    let meta = gtk::Label::builder()
        .label(format!("{} · {time}", n.app_name))
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["caption", "dim-label"])
        .build();
    let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat", "circular"]).build();
    nirikara_core::widgets::name(&close, "Dismiss");
    let top = gtk::Box::builder().spacing(6).build();
    top.append(&app_icon);
    top.append(&meta);
    top.append(&close);

    let summary = gtk::Label::builder()
        .label(one_paragraph(&n.summary))
        .xalign(0.0)
        .max_width_chars(40)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(2)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["heading"])
        .build();
    let body = gtk::Label::builder()
        .xalign(0.0)
        .max_width_chars(40)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(4)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .visible(!n.body.is_empty())
        .build();
    set_body(&body, &n.body);
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    texts.append(&summary);
    texts.append(&body);
    let middle = gtk::Box::builder().spacing(10).build();
    middle.append(&texts);
    if let Some(image) = &n.image {
        let img = gtk::Image::builder().gicon(image).pixel_size(48).valign(gtk::Align::Start).build();
        middle.append(&img);
    }

    let root =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).css_classes(["notification"]).build();
    root.append(&top);
    root.append(&middle);

    let buttons: Vec<_> = n.actions.iter().filter(|(key, _)| key != "default").collect();
    if !buttons.is_empty() {
        let row = gtk::Box::builder().spacing(6).homogeneous(true).build();
        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        stack.add_child(&row);
        for (key, label) in buttons {
            let b = gtk::Button::with_label(label);
            if key == REPLY {
                // The "inline-reply" button turns the row into a text field.
                let (reply, entry) = reply_row(label, n.id, svc);
                stack.add_child(&reply);
                // Weak: the button lives in the stack.
                let stack = stack.downgrade();
                b.connect_clicked(move |_| {
                    if let Some(stack) = stack.upgrade() {
                        stack.set_visible_child(&reply);
                        entry.grab_focus();
                    }
                });
            } else {
                let (svc, id, key) = (svc.clone(), n.id, key.clone());
                b.connect_clicked(move |_| svc.invoke(id, &key));
            }
            row.append(&b);
        }
        root.append(&stack);
    }

    let (s, id) = (svc.clone(), n.id);
    close.connect_clicked(move |_| s.close(id, DISMISSED));

    // A click on the card runs the "default" action, if the app has one.
    if n.actions.iter().any(|(key, _)| key == "default") {
        let click = gtk::GestureClick::new();
        let (s, id) = (svc.clone(), n.id);
        click.connect_released(move |_, _, _, _| s.invoke(id, "default"));
        middle.add_controller(click);
    }
    root.upcast()
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_paragraph_keeps_the_breaks() {
        assert_eq!(super::one_paragraph("a\r\nb\nc\rd"), "a\u{2028}b\u{2028}c\u{2028}d");
    }
}
