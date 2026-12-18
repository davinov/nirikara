//! A GNOME quick-settings tile: a rounded toggle with an optional arrow
//! that opens a sub-page.

use gtk::prelude::*;

#[derive(Clone)]
pub struct Tile {
    pub root: gtk::Box,
    button: gtk::Button,
    icon: gtk::Image,
    subtitle: gtk::Label,
    arrow: Option<gtk::Button>,
}

impl Tile {
    pub fn new(icon: &str, title: &str, with_arrow: bool) -> Self {
        let icon = gtk::Image::from_icon_name(icon);
        let title = gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build();
        let subtitle = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["caption", "dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(12)
            .visible(false)
            .build();
        let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        texts.append(&title);
        texts.append(&subtitle);
        let content = gtk::Box::builder().spacing(10).build();
        content.append(&icon);
        content.append(&texts);
        let button = gtk::Button::builder().child(&content).hexpand(true).build();
        let root = gtk::Box::builder().css_classes(["tile"]).hexpand(true).build();
        root.append(&button);
        let arrow = with_arrow.then(|| {
            let a = gtk::Button::from_icon_name("go-next-symbolic");
            super::name(&a, &format!("{} Details", title.label()));
            root.append(&a);
            a
        });
        Self { root, button, icon, subtitle, arrow }
    }

    pub fn set(&self, active: bool, subtitle: &str) {
        // libadwaita's accent button, with its hover, press and focus states.
        for b in std::iter::once(&self.button).chain(&self.arrow) {
            if active {
                b.add_css_class("suggested-action");
            } else {
                b.remove_css_class("suggested-action");
            }
        }
        // A button with a pressed state reads as a toggle button.
        self.button.update_state(&[gtk::accessible::State::Pressed(if active {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        })]);
        self.subtitle.set_label(subtitle);
        self.subtitle.set_visible(!subtitle.is_empty());
    }

    pub fn set_icon(&self, icon: &str) {
        self.icon.set_icon_name(Some(icon));
    }

    pub fn is_active(&self) -> bool {
        self.button.has_css_class("suggested-action")
    }

    /// `f` gets the state the user asks for (the opposite of the current one).
    pub fn on_toggle(&self, f: impl Fn(bool) + 'static) {
        let me = self.clone();
        self.button.connect_clicked(move |_| f(!me.is_active()));
    }

    pub fn on_arrow(&self, f: impl Fn() + 'static) {
        if let Some(a) = &self.arrow {
            a.connect_clicked(move |_| f());
        }
    }
}
