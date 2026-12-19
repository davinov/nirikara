//! System tray icons with their menus.

use super::{MenuItem, MenuType, ToggleState, ToggleType, Tray, TrayItem};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use nirikara_core::widgets;
use std::rc::Rc;

/// Fills `root` with one button per tray item.
pub fn build(tray: &Rc<Tray>, root: &gtk::Box) {
    let (t, root) = (tray.clone(), root.clone());
    tray.items.subscribe(move |items| {
        widgets::clear(&root);
        for item in items {
            root.append(&icon_button(&t, item));
        }
    });
}

fn icon(item: &TrayItem) -> gtk::Image {
    let it = &item.item;
    if let Some(name) = it.icon_name.as_deref().filter(|n| !n.is_empty()) {
        if let (Some(path), Some(display)) = (&it.icon_theme_path, gdk::Display::default()) {
            let theme = gtk::IconTheme::for_display(&display);
            if !path.is_empty() && !theme.search_path().iter().any(|p| p.as_os_str() == path.as_str()) {
                theme.add_search_path(path);
            }
        }
        return gtk::Image::from_icon_name(name);
    }
    // Pixmaps are ARGB32 in network byte order: GDK's A8r8g8b8.
    let best = it.icon_pixmap.as_ref().and_then(|v| v.iter().max_by_key(|p| p.width));
    match best {
        Some(p) if crate::pixels_fit(p.width, p.height, p.width.saturating_mul(4), 4, p.pixels.len()) => {
            let bytes = glib::Bytes::from(&p.pixels);
            let tex =
                gdk::MemoryTexture::new(p.width, p.height, gdk::MemoryFormat::A8r8g8b8, &bytes, (p.width * 4) as usize);
            gtk::Image::from_paintable(Some(&tex))
        }
        _ => gtk::Image::from_icon_name("image-missing-symbolic"),
    }
}

fn icon_button(tray: &Rc<Tray>, item: &TrayItem) -> gtk::Button {
    let button = gtk::Button::builder().child(&icon(item)).css_classes(["flat"]).build();
    let tip = item.item.tool_tip.as_ref().map(|t| t.title.clone()).or(item.item.title.clone());
    button.set_tooltip_text(tip.as_deref());
    nirikara_core::widgets::name(&button, tip.as_deref().unwrap_or(&item.item.id));

    let (t, it) = (tray.clone(), item.clone());
    button.connect_clicked(move |b| {
        if it.item.item_is_menu {
            show_menu(&t, &it, b);
        } else {
            t.activate(&it.address);
        }
    });
    let right = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let (t, it, b) = (tray.clone(), item.clone(), button.clone());
    right.connect_pressed(move |_, _, _, _| show_menu(&t, &it, &b));
    button.add_controller(right);
    button
}

fn show_menu(tray: &Rc<Tray>, item: &TrayItem, button: &gtk::Button) {
    tray.about_to_show(item);
    let Some(menu) = &item.menu else { return };
    let actions = gio::SimpleActionGroup::new();
    let model = gio::Menu::new();
    fill(&model, &menu.submenus, &actions, tray, item);
    button.insert_action_group("tray", Some(&actions));
    let popover = gtk::PopoverMenu::from_model(Some(&model));
    popover.set_parent(button);
    popover.set_has_arrow(false);
    popover.connect_closed(|p| {
        // Unparent after the click on an item has run its action.
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    popover.popup();
}

/// dbusmenu → GMenu. Separators start a new section.
fn fill(menu: &gio::Menu, items: &[MenuItem], actions: &gio::SimpleActionGroup, tray: &Rc<Tray>, owner: &TrayItem) {
    let mut section = gio::Menu::new();
    for it in items.iter().filter(|i| i.visible) {
        if it.menu_type == MenuType::Separator {
            menu.append_section(None, &section);
            section = gio::Menu::new();
            continue;
        }
        let label = it.label.clone().unwrap_or_default();
        if !it.submenu.is_empty() {
            let sub = gio::Menu::new();
            fill(&sub, &it.submenu, actions, tray, owner);
            section.append_submenu(Some(&label), &sub);
            continue;
        }
        let name = format!("i{}", it.id);
        let action = if it.toggle_type == ToggleType::CannotBeToggled {
            gio::SimpleAction::new(&name, None)
        } else {
            gio::SimpleAction::new_stateful(&name, None, &(it.toggle_state == ToggleState::On).to_variant())
        };
        action.set_enabled(it.enabled);
        let (tray, owner, id) = (tray.clone(), owner.clone(), it.id);
        action.connect_activate(move |_, _| tray.activate_menu_item(&owner, id));
        actions.add_action(&action);
        section.append(Some(&label), Some(&format!("tray.{name}")));
    }
    menu.append_section(None, &section);
}
