//! Small widgets shared by several pages.

pub mod slider;
pub mod tile;

use gtk::prelude::*;

/// Removes every child of a box.
pub fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// A sub-page header: back button, title, optional widget on the right.
pub fn header(title: &str, on_back: impl Fn() + 'static, end: Option<&gtk::Widget>) -> gtk::Box {
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").css_classes(["flat", "round"]).build();
    back.connect_clicked(move |_| on_back());
    let label = gtk::Label::builder().label(title).css_classes(["title-4"]).hexpand(true).xalign(0.0).build();
    let row = gtk::Box::builder().spacing(8).margin_bottom(8).build();
    row.append(&back);
    row.append(&label);
    if let Some(end) = end {
        row.append(end);
    }
    row
}

/// A scrolled boxed list that grows up to `max_height`.
pub fn scrolled_list(max_height: i32) -> (gtk::ScrolledWindow, gtk::ListBox) {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(max_height)
        .child(&list)
        .build();
    (scroll, list)
}

/// A round icon button, like the ones in the quick settings header.
pub fn round_button(icon: &str, tooltip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["round"]).build();
    b.connect_clicked(move |_| f());
    b
}
