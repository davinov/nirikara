//! The stories: each one shows a state of a component.

use crate::fake;
use crate::stage::Stage;
use gtk::prelude::*;
use niri_gtk_shell::island::Page;
use std::rc::Rc;

type Show = fn(&Stage);

// The island never lets an OSD or a popup cover an open panel, so these
// stories close the panel first (the sidebar resets the stage before each story).
const STORIES: &[(&str, Show)] = &[
    ("Island: idle", |_| {}),
    ("Island: volume OSD", |s| s.island.flash_osd("audio-volume-medium-symbolic", 0.6)),
    ("Island: notification", |s| {
        s.shell.services.notifications.add(fake::notification("New message", "Hello from the gallery!", false), false)
    }),
    ("Island: critical notification", |s| {
        s.shell
            .services
            .notifications
            .add(fake::notification("Battery low", "10 % left. Plug in the charger.", true), false)
    }),
    ("Quick settings", |s| s.island.show(Page::QuickSettings)),
    ("Calendar", |s| s.island.show(Page::Calendar)),
    ("Launcher", |s| s.island.show(Page::Launcher)),
    ("Power menu", |s| s.island.show(Page::Power)),
    ("Settings window", crate::settings::open),
];

pub fn sidebar(stage: &Rc<Stage>) -> gtk::Widget {
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).width_request(220).build();
    for (title, _) in STORIES {
        list.append(&gtk::Label::builder().label(*title).xalign(0.0).build());
    }
    let stage = stage.clone();
    // Activate, not select: clicking the same story again replays it.
    list.connect_row_activated(move |_, row| {
        if let Some((_, show)) = STORIES.get(row.index() as usize) {
            stage.reset();
            show(&stage);
        }
    });
    gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build().upcast()
}
