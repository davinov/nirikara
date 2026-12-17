//! Small widgets shared by several pages.

pub mod fit;
pub mod slider;
pub mod tile;

use gtk::prelude::*;

/// Removes every child of a box.
pub fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// The name a screen reader reads for an icon-only widget. A tooltip is only
/// its description.
pub fn name(widget: &impl IsA<gtk::Accessible>, text: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(text)]);
}

/// A sub-page header: back button, title, optional widget on the right.
pub fn header(title: &str, on_back: impl Fn() + 'static, end: Option<&gtk::Widget>) -> gtk::Box {
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").css_classes(["flat", "circular"]).build();
    name(&back, "Back");
    back.connect_clicked(move |_| on_back());
    let label = gtk::Label::builder().label(title).css_classes(["title-4"]).hexpand(true).xalign(0.0).build();
    let row = gtk::Box::builder().spacing(8).margin_bottom(8).build();
    row.append(&back);
    row.append(&label);
    if let Some(end) = end {
        if end.is::<gtk::Switch>() {
            name(end, title);
        }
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
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["circular"]).build();
    name(&b, tooltip);
    b.connect_clicked(move |_| f());
    b
}

/// Up and Down move the list's selection while `entry` keeps the focus.
pub fn arrow_keys(entry: &impl IsA<gtk::Widget>, list: &gtk::ListBox, scroll: &gtk::ScrolledWindow) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (list, scroll) = (list.clone(), scroll.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return gtk::glib::Propagation::Proceed,
        };
        let i = list.selected_row().map_or(0, |r| r.index() + step);
        if let Some(r) = list.row_at_index(i) {
            list.select_row(Some(&r));
            if let Some(b) = r.compute_bounds(&list) {
                scroll.vadjustment().clamp_page(b.y().into(), (b.y() + b.height()).into());
            }
        }
        gtk::glib::Propagation::Stop
    });
    entry.add_controller(keys);
}
