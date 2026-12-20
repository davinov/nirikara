//! Power menu. Actions that end the session ask for a second click.

use super::inhibitors::{self, Inhibitor};
use super::session;
use gtk::prelude::*;
use nirikara_core::Shell;
use nirikara_core::island::Island;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

type Action = Rc<dyn Fn()>;

/// Fake blocks for the gallery. None: ask logind.
pub type Fake = Rc<RefCell<Option<Vec<Inhibitor>>>>;

pub struct Power {
    pub root: gtk::Stack,
    blocks: gtk::Box,
    list: gtk::ListBox,
    fake: Fake,
}

impl Power {
    pub fn new(shell: &Rc<Shell>, island: Weak<Island>, fake: Fake) -> Rc<Self> {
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
        let entries: [(&str, &str, bool, Action); 4] = [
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
        // The apps that block suspend or shutdown, below the buttons.
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let blocks = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).visible(false).build();
        blocks.append(&gtk::Label::builder().label("Blocking Suspend and Shutdown").css_classes(["heading"]).xalign(0.0).margin_top(4).build());
        blocks.append(&list);
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).build();
        page.append(&row);
        page.append(&blocks);
        root.add_named(&page, Some("buttons"));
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
        Rc::new(Self { root, blocks, list, fake })
    }

    /// Back to the buttons, with the blocks of now: apps take and drop them at any time.
    pub fn reset(self: &Rc<Self>) {
        self.root.set_visible_child_name("buttons");
        if nirikara_core::is_fake() {
            return self.show_blocks(&self.fake.borrow().clone().unwrap_or_default());
        }
        let me = Rc::downgrade(self);
        nirikara_core::spawn(async move {
            let blocks = inhibitors::list().await;
            if let Some(me) = me.upgrade() {
                me.show_blocks(&blocks);
            }
        });
    }

    fn show_blocks(&self, blocks: &[Inhibitor]) {
        self.list.remove_all();
        for b in blocks {
            let app = inhibitors::app(b);
            let title = app.as_ref().map(|a| a.name().to_string()).unwrap_or_else(|| b.who.clone());
            let icon = match app.and_then(|a| a.icon()) {
                Some(icon) => gtk::Image::from_gicon(&icon),
                None => gtk::Image::from_icon_name("application-x-executable-symbolic"),
            };
            icon.set_icon_size(gtk::IconSize::Large);
            // Own labels, not an AdwActionRow: a long reason wraps at the
            // width of the buttons, instead of making the menu wider.
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).build();
            text.append(&gtk::Label::builder().label(&title).xalign(0.0).wrap(true).max_width_chars(24).build());
            text.append(&gtk::Label::builder().label(&b.why).xalign(0.0).wrap(true).max_width_chars(24).css_classes(["caption", "dim-label"]).build());
            let content = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_top(8).margin_bottom(8).build();
            content.append(&icon);
            content.append(&text);
            let row = gtk::ListBoxRow::builder().activatable(false).child(&content).build();
            self.list.append(&row);
        }
        self.blocks.set_visible(!blocks.is_empty());
    }
}
