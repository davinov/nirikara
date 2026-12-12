//! A new notification, shown inside the island.

use crate::widgets::{self, notification};
use gtk::prelude::*;
use niri_shell_services::notifications::{Notification, Notifications};
use std::rc::Rc;

pub struct Popup {
    pub root: gtk::Box,
    svc: Rc<Notifications>,
}

impl Popup {
    pub fn new(svc: Rc<Notifications>) -> Self {
        let root = gtk::Box::builder().width_request(380).css_classes(["island-page", "panel"]).build();
        Self { root, svc }
    }

    pub fn set(&self, n: &Notification) {
        widgets::clear(&self.root);
        self.root.append(&notification::card(n, &self.svc));
    }
}
