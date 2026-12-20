//! Privacy: an icon in the island, right after the clock, while an app uses
//! the microphone, a camera, a screen share or the location. Its tooltip names
//! the apps, except for the location: geoclue does not tell which app uses it.
//! While the screen is shared, notifications do not pop up.

mod gallery;
mod service;

pub use service::*;

use adw::prelude::*;
use nirikara_core::prefs::switch_row;
use nirikara_core::{Module, Registry, Shell};
use std::rc::Rc;

pub const MODULE: Module = Module { id: "privacy", title: "Privacy", icon: "audio-input-microphone-symbolic", description: "An icon in the island while an app uses the microphone, a camera, a screen share or the location.", start, prefs };

type Pick = fn(&InUse) -> &Vec<String>;

const KINDS: [(&str, &str, Pick); 3] = [
    ("audio-input-microphone-symbolic", "Microphone", |u| &u.mic),
    ("camera-web-symbolic", "Camera", |u| &u.camera),
    ("video-display-symbolic", "Screen share", |u| &u.screen),
];

thread_local! {
    static CURRENT: std::cell::RefCell<std::rc::Weak<Privacy>> = Default::default();
}

/// True while the screen is shared. False while the module is off.
pub fn sharing() -> bool {
    CURRENT.with(|c| c.borrow().upgrade()).is_some_and(|p| !p.state.get().screen.is_empty())
}

fn start(shell: &Rc<Shell>, reg: &mut Registry) {
    let privacy = Privacy::new();
    CURRENT.with(|c| c.replace(Rc::downgrade(&privacy)));
    if nirikara_core::is_fake() {
        gallery::add(&privacy, reg);
    }
    hold_popups(shell, &privacy);
    // One zone for the four icons, hidden while nothing is in use.
    reg.status_zone(None, move |_| {
        let zone = gtk::Box::builder().spacing(8).build();
        for (icon, label, pick) in KINDS {
            let img = gtk::Image::builder().icon_name(icon).css_classes(["error"]).build();
            let i = img.clone();
            privacy.state.subscribe(move |u| {
                let apps = pick(u);
                i.set_visible(!apps.is_empty());
                let text = format!("{label}: {}", apps.join(", "));
                i.set_tooltip_text(Some(&text));
                nirikara_core::widgets::name(&i, &text);
            });
            zone.append(&img);
        }
        let img = gtk::Image::builder().icon_name("location-services-active-symbolic").css_classes(["error"]).build();
        img.set_tooltip_text(Some("Location"));
        nirikara_core::widgets::name(&img, "Location");
        let i = img.clone();
        privacy.state.subscribe(move |u| i.set_visible(u.location));
        zone.append(&img);
        let z = zone.clone();
        privacy.state.subscribe(move |u| z.set_visible(u != &InUse::default()));
        zone.upcast()
    });
}

/// Holds the notification popups while the screen is shared.
fn hold_popups(shell: &Rc<Shell>, privacy: &Rc<Privacy>) {
    let apply = {
        let (config, state) = (shell.config.clone(), privacy.state.clone());
        move || {
            let on = config.get().privacy.hide_popups_while_sharing && !state.get().screen.is_empty();
            if let Some(notes) = crate::notifications::current() {
                notes.hold(on);
            }
        }
    };
    let a = apply.clone();
    privacy.state.subscribe(move |_| a());
    shell.config.subscribe(move |_| apply());
    nirikara_core::on_drop(|| {
        // The old registry may keep the service alive a bit longer: forget it now.
        CURRENT.with(|c| c.replace(Default::default()));
        if let Some(notes) = crate::notifications::current() {
            notes.hold(false);
        }
    });
}

fn prefs(p: &mut nirikara_core::prefs::Prefs) {
    let on = p.config.privacy.hide_popups_while_sharing;
    let row = switch_row(
        "Hide Notifications While Sharing",
        on,
        p.set(|c, on: bool| c.privacy.hide_popups_while_sharing = on),
    );
    row.set_subtitle("They stay in the list. A summary shows when sharing stops.");
    p.row("shell", "Notifications", &row);
}
