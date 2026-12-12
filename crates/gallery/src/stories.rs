//! The stories: each one shows a state of a component.

use crate::fake;
use gtk::prelude::*;
use niri_gtk_shell::island::{Island, Page};
use niri_gtk_shell::shell::Shell;
use std::rc::Rc;

type Show = fn(&Shell, &Island);

// The island never lets an OSD or a popup cover an open panel, so these
// stories close the panel first (the sidebar runs `collapse` before each story).
const STORIES: &[(&str, Show)] = &[
    ("Island: idle", |_, _| {}),
    ("Island: volume OSD", |_, i| i.flash_osd("audio-volume-medium-symbolic", 0.6)),
    ("Island: notification", |s, _| {
        s.services.notifications.add(fake::notification("New message", "Hello from the gallery!", false), false)
    }),
    ("Island: critical notification", |s, _| {
        s.services.notifications.add(fake::notification("Battery low", "10 % left. Plug in the charger.", true), false)
    }),
    ("Quick settings", |_, i| i.show(Page::QuickSettings)),
    ("Calendar", |_, i| i.show(Page::Calendar)),
    ("Launcher", |_, i| i.show(Page::Launcher)),
    ("Power menu", |_, i| i.show(Page::Power)),
];

pub fn sidebar(shell: &Rc<Shell>, island: &Rc<Island>) -> gtk::Widget {
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).width_request(220).build();
    for (title, _) in STORIES {
        list.append(&gtk::Label::builder().label(*title).xalign(0.0).build());
    }
    let (shell, island) = (shell.clone(), island.clone());
    // Activate, not select: clicking the same story again replays it.
    list.connect_row_activated(move |_, row| {
        if let Some((_, show)) = STORIES.get(row.index() as usize) {
            island.collapse();
            show(&shell, &island);
        }
    });
    gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build().upcast()
}
