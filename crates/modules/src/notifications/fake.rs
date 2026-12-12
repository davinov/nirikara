//! Gallery: sample notifications, knobs and stories.

use super::{Notification, Notifications};
use gtk::{gio, glib};
use niri_shell_core::knobs::switch;
use niri_shell_core::{Registry, Shell};
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static NEXT_ID: Cell<u32> = const { Cell::new(1) };
}

fn notification(summary: &str, body: &str, critical: bool) -> Notification {
    let id = NEXT_ID.with(|n| n.replace(n.get() + 1));
    Notification {
        id,
        app_name: "Gallery".into(),
        app_icon: Some(gio::ThemedIcon::new("mail-unread-symbolic").into()),
        image: None,
        summary: summary.into(),
        body: body.into(),
        actions: vec![("reply".into(), "Reply".into()), ("archive".into(), "Archive".into())],
        critical,
        timeout: None,
        time: glib::DateTime::now_local().expect("local time"),
    }
}

pub fn gallery(shell: &Rc<Shell>, svc: &Rc<Notifications>, reg: &mut Registry) {
    // Two old notifications in the list, with no popup.
    for (summary, body) in [("Build finished", "cargo build took 12 s"), ("Meeting", "Stand-up in 10 minutes")] {
        svc.add(notification(summary, body, false), false);
    }
    svc.popup.set(None);

    let config = shell.config.clone();
    let dnd = switch("Do Not Disturb", false, move |on| {
        let mut c = config.get();
        c.notifications.do_not_disturb = on;
        config.update(c);
    });
    let row = dnd.clone();
    shell.config.subscribe(move |c| row.set_active(c.notifications.do_not_disturb));
    let clear = adw::ButtonRow::builder().title("Clear All").build();
    let s = svc.clone();
    clear.connect_activated(move |_| s.clear());
    reg.gallery_row("shell", "Notifications", &dnd);
    reg.gallery_row("shell", "Notifications", &clear);

    let s = svc.clone();
    reg.gallery_story("Island: notification", move |_| {
        s.add(notification("New message", "Hello from the gallery!", false), false)
    });
    let s = svc.clone();
    reg.gallery_story("Island: critical notification", move |_| {
        s.add(notification("Battery low", "10 % left. Plug in the charger.", true), false)
    });
    reg.gallery_story("Calendar", |i| i.show("calendar"));
}
