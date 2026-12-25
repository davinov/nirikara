//! Knobs: controls that change the fake data while a story runs.
//! The modules add theirs; the gallery adds the appearance ones.

use adw::prelude::*;
use nirikara_core::Shell;
use nirikara_core::knobs::{spin, switch};
use std::rc::Rc;

fn appearance(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    // Light/dark for this window only: the fake service and "Always Dark" drive the
    // app's style manager (the shell's Style leaves it alone in the gallery).
    let scheme = {
        let (dark, config) = (shell.appearance.dark.clone(), shell.config.clone());
        move || {
            let on = dark.get() || config.get().appearance.stays_dark();
            adw::StyleManager::default().set_color_scheme(if on {
                adw::ColorScheme::ForceDark
            } else {
                adw::ColorScheme::ForceLight
            });
        }
    };
    let s = scheme.clone();
    shell.appearance.dark.subscribe(move |_| s());
    shell.config.subscribe(move |_| scheme());
    let a = shell.appearance.clone();
    let dark = switch("Dark Style", a.dark.get(), move |on| a.set_dark(on));
    // Follow the tile in quick settings too. Setting the same value again does nothing.
    let row = dark.clone();
    shell.appearance.dark.subscribe(move |on| row.set_active(*on));
    let config = shell.config.clone();
    let black = switch("Solid Black", config.get().appearance.black, move |on| {
        let mut c = config.get();
        c.appearance.black = on;
        config.update(c);
    });
    let row = black.clone();
    shell.config.subscribe(move |c| row.set_active(c.appearance.black));
    let config = shell.config.clone();
    let opacity = spin("Glass Opacity", 0.0, 1.0, 0.05, config.get().appearance.opacity, move |v| {
        let mut c = config.get();
        c.appearance.opacity = v;
        config.update(c);
    });
    opacity.set_digits(2);
    let config = shell.config.clone();
    let open = spin("Glass Opacity When Open", 0.0, 1.0, 0.05, config.get().appearance.opacity_open, move |v| {
        let mut c = config.get();
        c.appearance.opacity_open = v;
        config.update(c);
    });
    open.set_digits(2);
    let config = shell.config.clone();
    let attached = switch("Attached to Screen Edges", config.get().appearance.attached, move |on| {
        let mut c = config.get();
        c.appearance.attached = on;
        config.update(c);
    });
    // Follow the settings window too.
    let row = attached.clone();
    shell.config.subscribe(move |c| row.set_active(c.appearance.attached));
    let g = adw::PreferencesGroup::builder().title("Appearance").build();
    g.add(&dark);
    g.add(&black);
    g.add(&opacity);
    g.add(&open);
    g.add(&attached);
    g
}

pub fn panel(shell: &Rc<Shell>) -> gtk::Widget {
    let hardware = adw::PreferencesPage::new();
    let parts = adw::PreferencesGroup::builder().description("Switch a part off to see a machine without it").build();
    hardware.add(&parts);
    let page = adw::PreferencesPage::new();
    page.add(&appearance(shell));

    // The modules' rows, grouped by title in order of appearance.
    let mut groups: Vec<(&str, adw::PreferencesGroup)> = Vec::new();
    for (tab, title, row) in &shell.registry().gallery.rows {
        let g = if *tab == "hardware" {
            parts.clone()
        } else if let Some((_, g)) = groups.iter().find(|(t, _)| t == title) {
            g.clone()
        } else {
            let g = adw::PreferencesGroup::builder().title(*title).build();
            page.add(&g);
            groups.push((title, g.clone()));
            g
        };
        g.add(row);
    }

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
