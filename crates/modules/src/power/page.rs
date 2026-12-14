//! Power menu. Actions that end the session ask for a second click.

use super::session;
use gtk::prelude::*;
use nirikara_core::Shell;
use nirikara_core::island::Island;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

type Action = Rc<dyn Fn()>;

pub struct Power {
    pub root: gtk::Stack,
}

impl Power {
    pub fn new(shell: &Rc<Shell>, island: Weak<Island>) -> Rc<Self> {
        let root = gtk::Stack::builder()
            .css_classes(["island-page", "panel"])
            .vhomogeneous(false)
            .hhomogeneous(false)
            .interpolate_size(true)
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();

        let pending: Rc<RefCell<Option<Action>>> = Rc::default();
        let question = gtk::Label::builder().css_classes(["title-4"]).build();
        let confirm = gtk::Button::builder().css_classes(["pill", "destructive-action"]).build();
        let cancel = gtk::Button::builder().label("Cancel").css_classes(["pill"]).build();
        let confirm_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).build();
        let buttons = gtk::Box::builder().spacing(10).homogeneous(true).build();
        buttons.append(&cancel);
        buttons.append(&confirm);
        confirm_box.append(&question);
        confirm_box.append(&buttons);

        let row = gtk::Box::builder().spacing(14).build();
        let entries: [(&str, &str, bool, Action); 5] = [
            ("system-lock-screen-symbolic", "Lock", false, Rc::new(super::lock)),
            ("weather-clear-night-symbolic", "Suspend", false, Rc::new(session::suspend)),
            ("system-log-out-symbolic", "Log Out", true, {
                let s = shell.clone();
                Rc::new(move || super::log_out(&s))
            }),
            ("system-reboot-symbolic", "Restart", true, Rc::new(session::reboot)),
            ("system-shutdown-symbolic", "Power Off", true, Rc::new(session::power_off)),
        ];
        for (icon, label, ask, action) in entries {
            let button = gtk::Button::builder().icon_name(icon).css_classes(["circular", "power-button"]).build();
            nirikara_core::widgets::name(&button, label);
            let item = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            item.append(&button);
            item.append(&gtk::Label::builder().label(label).css_classes(["caption"]).build());
            row.append(&item);
            let (root, island, pending, question, confirm) =
                (root.clone(), island.clone(), pending.clone(), question.clone(), confirm.clone());
            button.connect_clicked(move |_| {
                if ask {
                    question.set_label(&format!("{label}?"));
                    confirm.set_label(label);
                    pending.replace(Some(action.clone()));
                    root.set_visible_child_name("confirm");
                } else {
                    if let Some(i) = island.upgrade() {
                        i.collapse();
                    }
                    action();
                }
            });
        }
        root.add_named(&row, Some("buttons"));
        root.add_named(&confirm_box, Some("confirm"));

        let r = root.clone();
        cancel.connect_clicked(move |_| r.set_visible_child_name("buttons"));
        confirm.connect_clicked(move |_| {
            if let Some(i) = island.upgrade() {
                i.collapse();
            }
            if let Some(action) = pending.take() {
                action();
            }
        });
        Rc::new(Self { root })
    }

    pub fn reset(&self) {
        self.root.set_visible_child_name("buttons");
    }
}
