//! Power menu. Actions that end the session ask for a second click.

use super::inhibitors::{self, Inhibitor};
use super::session::{self, Targets};
use adw::prelude::*;
use nirikara_core::island::Island;
use nirikara_core::{Observable, Shell, widgets};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

type Action = Rc<dyn Fn()>;
/// Shows the confirm view: the question, the button's label, and the action.
type Ask = Rc<dyn Fn(&str, &str, Action)>;

/// Fake blocks for the gallery. None: ask logind.
pub type Fake = Rc<RefCell<Option<Vec<Inhibitor>>>>;

pub struct Power {
    pub root: gtk::Stack,
    blocks: gtk::Box,
    list: gtk::ListBox,
    fake: Fake,
}

impl Power {
    pub fn new(shell: &Rc<Shell>, island: Weak<Island>, targets: &Rc<Observable<Targets>>, fake: Fake) -> Rc<Self> {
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

        let ask: Ask = {
            let (root, pending, question, confirm) = (root.clone(), pending.clone(), question.clone(), confirm.clone());
            Rc::new(move |q, label, action| {
                question.set_label(q);
                confirm.set_label(label);
                pending.replace(Some(action));
                root.set_visible_child_name("confirm");
            })
        };

        let row = gtk::Box::builder().spacing(14).build();
        let entries: [(&str, &str, bool, Action); 5] = [
            ("weather-clear-night-symbolic", "Suspend", false, Rc::new(session::suspend)),
            // No confirm step, like Suspend: the session is saved to disk.
            ("weather-snow-symbolic", "Hibernate", false, Rc::new(session::hibernate)),
            ("system-log-out-symbolic", "Log Out", true, {
                let s = shell.clone();
                Rc::new(move || super::log_out(&s))
            }),
            ("system-reboot-symbolic", "Restart", true, Rc::new(session::reboot)),
            ("system-shutdown-symbolic", "Power Off", true, Rc::new(session::power_off)),
        ];
        for (icon, label, needs_ok, action) in entries {
            let (item, split, button) = round(icon, label);
            row.append(&item);
            let (island, ask) = (island.clone(), ask.clone());
            button.connect_clicked(move |_| {
                if needs_ok {
                    ask(&format!("{label}?"), label, action.clone());
                } else {
                    if let Some(i) = island.upgrade() {
                        i.collapse();
                    }
                    action();
                }
            });
            if label == "Hibernate" {
                // Only when logind says it works: it needs swap and a resume setup.
                targets.subscribe(move |t| item.set_visible(t.hibernate));
                continue;
            }
            if label == "Restart" {
                // A split button, like the quick settings tiles. The arrow opens the
                // list of places to restart to, when the system has some.
                let arrow = gtk::Button::builder().icon_name("go-next-symbolic").css_classes(["power-arrow"]).build();
                widgets::name(&arrow, "Restart To");
                let r = root.clone();
                arrow.connect_clicked(move |_| r.set_visible_child_name("restart-to"));
                split.append(&arrow);
                targets.subscribe(move |t| {
                    arrow.set_visible(t.any());
                    if t.any() {
                        split.add_css_class("split");
                    } else {
                        split.remove_css_class("split");
                    }
                });
            }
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
        root.add_named(&restart_to(&root, targets, &ask), Some("restart-to"));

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

/// A round button with its label below. Returns the item, the box around
/// the button (an arrow can join it there), and the button.
fn round(icon: &str, label: &str) -> (gtk::Box, gtk::Box, gtk::Button) {
    let button = gtk::Button::builder().icon_name(icon).css_classes(["circular", "power-button"]).build();
    widgets::name(&button, label);
    let split = gtk::Box::builder().css_classes(["power-split"]).halign(gtk::Align::Center).build();
    split.append(&button);
    let item = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    item.append(&split);
    item.append(&gtk::Label::builder().label(label).css_classes(["caption"]).build());
    (item, split, button)
}

/// The list of places to restart to: the firmware setup, then each boot entry.
fn restart_to(root: &gtk::Stack, targets: &Rc<Observable<Targets>>, ask: &Ask) -> gtk::Box {
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).width_request(320).build();
    let r = root.clone();
    page.append(&widgets::header("Restart To", move || r.set_visible_child_name("buttons"), None));
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    page.append(&list);

    let ask = ask.clone();
    targets.subscribe(move |t| {
        list.remove_all();
        let add = |icon: &str, name: String, entry: Option<String>| {
            let row = adw::ActionRow::builder().title(&name).activatable(true).build();
            row.add_prefix(&gtk::Image::from_icon_name(icon));
            let ask = ask.clone();
            row.connect_activated(move |_| {
                let entry = entry.clone();
                ask(&format!("Restart to {name}?"), "Restart", Rc::new(move || session::reboot_to(entry.clone())));
            });
            list.append(&row);
        };
        if t.firmware {
            add("application-x-firmware-symbolic", "Firmware Setup".into(), None);
        }
        for id in &t.entries {
            if let Some(name) = session::entry_name(id) {
                add("drive-harddisk-system-symbolic", name, Some(id.clone()));
            }
        }
    });
    page
}
