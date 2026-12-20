//! Accessibility sub-page: one switch per option.

use super::{Accessibility, OPTS};
use adw::prelude::*;
use nirikara_core::widgets;
use std::rc::Rc;

pub fn page(a11y: &Rc<Accessibility>, back: impl Fn() + 'static) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Accessibility", back, None));
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    page.append(&list);
    for opt in OPTS {
        let row = adw::SwitchRow::builder().title(opt.title()).build();
        let a = a11y.clone();
        row.connect_active_notify(move |r| {
            if a.state(opt).get() != r.is_active() {
                a.set(opt, r.is_active());
            }
        });
        let r = row.clone();
        a11y.state(opt).subscribe(move |on| r.set_active(*on));
        list.append(&row);
    }
    page
}
