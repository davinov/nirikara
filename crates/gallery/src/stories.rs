//! The stories: each one shows a state of a component.
//! The modules add theirs; the gallery adds the core ones and the settings window.

use crate::stage::Stage;
use gtk::glib;
use gtk::prelude::*;
use nirikara_core::island;
use std::rc::Rc;

enum Story {
    Own(fn(&Stage)),
    /// An index in the registry's gallery stories.
    Module(usize),
}

/// `first`: the title of a story to open at start (the --story option).
pub fn sidebar(stage: &Rc<Stage>, first: Option<&str>) -> gtk::Widget {
    let mut stories: Vec<(&str, Story)> = vec![
        ("Island: idle", Story::Own(|_| {})),
        ("Quick settings", Story::Own(|s| s.island.show(island::QUICK_SETTINGS))),
    ];
    let module_stories = &stage.shell.registry().gallery.stories;
    stories.extend(module_stories.iter().enumerate().map(|(i, (name, _))| (*name, Story::Module(i))));
    stories.push(("Settings window", Story::Own(crate::settings::open)));
    stories.push((
        "Settings: Night Light",
        Story::Own(|s| {
            crate::settings::open(s);
            nirikara_settings::show_module("night_light");
        }),
    ));
    // Search providers: GNOME's keys, in memory.
    stories.push((
        "Settings: App Launcher",
        Story::Own(|s| {
            crate::settings::open(s);
            nirikara_settings::show_module("launcher");
        }),
    ));
    // A plugin's settings page, on the gallery's own options file.
    stories.push((
        "Settings: System Updates",
        Story::Own(|s| {
            crate::settings::open(s);
            nirikara_settings::show_module("plugin.updates");
        }),
    ));
    // The stripes pattern hides swirl and shows its own row.
    stories.push(("Settings: Background stripes", Story::Own(|s| stripes(s, false))));
    stories.push(("Settings: Background stripes across", Story::Own(|s| stripes(s, true))));
    stories.push(("Lock screen", Story::Own(crate::lock::open)));

    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).width_request(220).build();
    for (title, _) in &stories {
        list.append(&gtk::Label::builder().label(*title).xalign(0.0).build());
    }
    let first = first.and_then(|name| stories.iter().position(|(t, _)| *t == name));
    if let Some(row) = first.and_then(|i| list.row_at_index(i as i32)) {
        // After the window shows: the stage needs its size.
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            row.activate();
        });
    }
    let stories: Vec<Story> = stories.into_iter().map(|(_, s)| s).collect();
    let stage = stage.clone();
    // Activate, not select: clicking the same story again replays it.
    // The island never lets an OSD or a popup cover an open panel, so the stage resets first.
    list.connect_row_activated(move |_, row| {
        stage.reset();
        match stories.get(row.index() as usize) {
            Some(Story::Own(show)) => show(&stage),
            Some(Story::Module(i)) => (stage.shell.registry().gallery.stories[*i].1)(&stage.island),
            None => {}
        }
    });
    gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).build().upcast()
}

/// Sets the fake config to the stripes pattern, then opens the Background page.
fn stripes(stage: &Stage, horizontal: bool) {
    use nirikara_config::{Mode, Pattern};
    let mut c = stage.shell.config.get();
    c.background.mode = Mode::Generative;
    c.background.generative.pattern = Pattern::Stripes;
    c.background.generative.horizontal = horizontal;
    stage.shell.config.update(c);
    crate::settings::open(stage);
    nirikara_settings::show_module("background");
}
