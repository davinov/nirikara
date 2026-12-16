//! Power mode sub-page: the three profiles, pick one directly.

use super::{PROFILES, PowerProfiles, label};
use adw::prelude::*;
use nirikara_core::widgets;
use std::rc::Rc;

pub fn page(pp: &Rc<PowerProfiles>, back: impl Fn() + 'static) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Power Mode", back, None));
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    page.append(&list);

    let mut checks = Vec::new();
    for profile in PROFILES {
        let check = gtk::Image::builder().icon_name("object-select-symbolic").visible(false).build();
        let row = adw::ActionRow::builder().title(label(profile)).activatable(true).build();
        row.add_prefix(&gtk::Image::from_icon_name(&format!("power-profile-{profile}-symbolic")));
        row.add_suffix(&check);
        let p = pp.clone();
        row.connect_activated(move |_| p.set(profile));
        list.append(&row);
        checks.push((profile, check));
    }
    pp.active.subscribe(move |a| {
        for (profile, check) in &checks {
            check.set_visible(a.as_deref() == Some(*profile));
        }
    });
    page
}
