//! Knobs: controls that change the fake data while a story runs.

use crate::fake;
use adw::prelude::*;
use niri_gtk_shell::shell::Shell;
use std::rc::Rc;

fn switch(title: &str, active: bool, f: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    row.connect_active_notify(move |r| f(r.is_active()));
    row
}

fn spin(title: &str, min: f64, max: f64, step: f64, value: f64, f: impl Fn(f64) + 'static) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    row.set_value(value);
    row.connect_value_notify(move |r| f(r.value()));
    row
}

fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(title).build();
    rows.iter().for_each(|r| g.add(*r));
    g
}

pub fn panel(shell: &Rc<Shell>) -> gtk::Widget {
    let s = &shell.services;
    let hardware = adw::PreferencesPage::new();
    hardware.add(&crate::hardware::group(shell));
    let page = adw::PreferencesPage::new();

    // Light/dark for this window only: the fake service drives the app's style manager.
    let style = adw::StyleManager::default();
    s.appearance.dark.subscribe(move |dark| {
        style.set_color_scheme(if *dark { adw::ColorScheme::ForceDark } else { adw::ColorScheme::ForceLight });
    });
    let appearance = s.appearance.clone();
    let dark = switch("Dark Style", s.appearance.dark.get(), move |on| appearance.set_dark(on));
    // Follow the tile in quick settings too. Setting the same value again does nothing.
    let row = dark.clone();
    s.appearance.dark.subscribe(move |on| row.set_active(*on));
    let config = shell.config.clone();
    let opacity = spin("Pill Opacity", 0.0, 1.0, 0.05, config.get().appearance.opacity, move |v| {
        let mut c = config.get();
        c.appearance.opacity = v;
        config.update(c);
    });
    opacity.set_digits(2);
    let config = shell.config.clone();
    let attached = switch("Attached to Screen Edges", config.get().appearance.attached, move |on| {
        let mut c = config.get();
        c.appearance.attached = on;
        config.update(c);
    });
    // Follow the settings window too.
    let row = attached.clone();
    shell.config.subscribe(move |c| row.set_active(c.appearance.attached));
    page.add(&group("Appearance", &[dark.upcast_ref(), opacity.upcast_ref(), attached.upcast_ref()]));

    let niri = s.niri.state.clone();
    let workspaces = spin("Workspaces", 0.0, 9.0, 1.0, 4.0, move |v| niri.update(fake::workspaces(v as u8)));
    let tray = s.tray.items.clone();
    let icons = spin("Tray Icons", 0.0, 5.0, 1.0, 3.0, move |v| tray.set(fake::tray_items(v as usize)));
    icons.set_subtitle("The first one opens a menu");
    page.add(&group("Wings", &[workspaces.upcast_ref(), icons.upcast_ref()]));

    let config = shell.config.clone();
    let dnd = switch("Do Not Disturb", false, move |on| {
        let mut c = config.get();
        c.notifications.do_not_disturb = on;
        config.update(c);
    });
    let row = dnd.clone();
    shell.config.subscribe(move |c| row.set_active(c.notifications.do_not_disturb));
    let n = s.notifications.clone();
    let clear = adw::ButtonRow::builder().title("Clear All").build();
    clear.connect_activated(move |_| n.clear());
    page.add(&group("Notifications", &[dnd.upcast_ref(), clear.upcast_ref()]));

    // Two tabs, so each list stays short.
    let stack = adw::ViewStack::builder().vexpand(true).build();
    stack.add_titled_with_icon(&hardware, Some("hardware"), "Hardware", "computer-symbolic");
    stack.add_titled_with_icon(&page, Some("shell"), "Shell", "preferences-desktop-appearance-symbolic");
    let switcher =
        adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).margin_top(6).build();
    let panel = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(340).build();
    panel.append(&switcher);
    panel.append(&stack);
    panel.upcast()
}
