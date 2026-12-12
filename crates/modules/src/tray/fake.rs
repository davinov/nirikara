//! Gallery: sample tray apps. Their clicks go nowhere: no app is behind them.

use super::{MenuItem, MenuType, StatusNotifierItem, ToggleState, ToggleType, Tray, TrayItem, TrayMenu};
use adw::prelude::*;
use niri_shell_core::Registry;
use niri_shell_core::knobs::spin;
use std::rc::Rc;

/// Sample tray apps: (id, title, theme icon). The first one has a menu.
const TRAY_APPS: [(&str, &str, &str); 5] = [
    ("music", "Music Player", "media-playback-start-symbolic"),
    ("mail", "Mail", "mail-unread-symbolic"),
    ("vpn", "VPN Client", "network-vpn-symbolic"),
    ("weather", "Weather", "weather-few-clouds-symbolic"),
    ("printer", "Printer", "printer-symbolic"),
];

fn menu_item(id: i32, label: &str) -> MenuItem {
    MenuItem { id, label: Some(label.into()), enabled: true, visible: true, ..Default::default() }
}

/// A menu with a toggle, a separator and a submenu, to see every kind of entry.
fn tray_menu() -> TrayMenu {
    let shuffle =
        MenuItem { toggle_type: ToggleType::Checkmark, toggle_state: ToggleState::On, ..menu_item(2, "Shuffle") };
    let separator = MenuItem { menu_type: MenuType::Separator, ..menu_item(3, "") };
    let playlists =
        MenuItem { submenu: vec![menu_item(5, "Favorites"), menu_item(6, "Recent")], ..menu_item(4, "Playlists") };
    TrayMenu { id: 0, submenus: vec![menu_item(1, "Play"), shuffle, playlists, separator, menu_item(7, "Quit")] }
}

/// The first `count` sample tray items. Their clicks go nowhere: no app is behind them.
fn tray_items(count: usize) -> Vec<TrayItem> {
    TRAY_APPS
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, (id, title, icon))| TrayItem {
            address: format!(":fake.{id}"),
            item: StatusNotifierItem {
                id: (*id).into(),
                category: Default::default(),
                title: Some((*title).into()),
                status: Default::default(),
                window_id: 0,
                icon_theme_path: None,
                icon_name: Some((*icon).into()),
                icon_pixmap: None,
                overlay_icon_name: None,
                overlay_icon_pixmap: None,
                attention_icon_name: None,
                attention_icon_pixmap: None,
                attention_movie_name: None,
                tool_tip: None,
                item_is_menu: i == 0,
                menu: None,
            },
            menu: (i == 0).then(tray_menu),
        })
        .collect()
}

pub fn gallery(tray: &Rc<Tray>, reg: &mut Registry) {
    tray.items.set(tray_items(3));
    let items = tray.items.clone();
    let row = spin("Tray Icons", 0.0, 5.0, 1.0, 3.0, move |v| items.set(tray_items(v as usize)));
    row.set_subtitle("The first one opens a menu");
    reg.gallery_row("shell", "Wings", &row);
}
