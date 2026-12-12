//! Sample data for the fake services.

use gtk::{gio, glib};
use niri_gtk_shell::shell::Shell;
use niri_ipc::Workspace;
use niri_shell_services::audio::AudioState;
use niri_shell_services::battery::BatteryState;
use niri_shell_services::bluetooth::{BluetoothState, Device};
use niri_shell_services::network::{AccessPoint, NetworkState, Primary, Vpn};
use niri_shell_services::niri::NiriState;
use niri_shell_services::notifications::Notification;
use niri_shell_services::tray::{MenuItem, MenuType, StatusNotifierItem, ToggleState, ToggleType, TrayItem, TrayMenu};
use std::cell::Cell;

/// The connector name of the fake output.
pub const OUTPUT: &str = "DEMO-1";

thread_local! {
    static NEXT_ID: Cell<u32> = const { Cell::new(1) };
}

pub fn notification(summary: &str, body: &str, critical: bool) -> Notification {
    let id = NEXT_ID.with(|n| n.replace(n.get() + 1));
    Notification {
        id,
        app_name: "Gallery".into(),
        app_icon: Some(gio::ThemedIcon::new("mail-unread-symbolic").into()),
        image: None,
        summary: summary.into(),
        body: body.into(),
        actions: vec![("reply".into(), "Reply".into()), ("archive".into(), "Archive".into())],
        critical,
        timeout: None,
        time: glib::DateTime::now_local().expect("local time"),
    }
}

pub fn battery_icon(percent: f64, charging: bool) -> String {
    let level = (percent / 10.0).round() as u32 * 10;
    format!("battery-level-{level}{}-symbolic", if charging { "-charging" } else { "" })
}

fn workspace(idx: u8, focused: bool) -> Workspace {
    Workspace {
        id: idx.into(),
        idx,
        name: None,
        output: Some(OUTPUT.into()),
        is_urgent: false,
        is_active: focused,
        is_focused: focused,
        active_window_id: None,
    }
}

pub fn workspaces(count: u8) -> NiriState {
    NiriState { workspaces: (1..=count).map(|i| workspace(i, i == 1)).collect(), focused_output: Some(OUTPUT.into()) }
}

pub fn battery() -> BatteryState {
    BatteryState { present: true, percent: 72.0, charging: false, icon: battery_icon(72.0, false) }
}

pub fn audio() -> Option<AudioState> {
    Some(AudioState { volume: 0.6, muted: false })
}

pub fn network() -> NetworkState {
    let ap =
        |ssid: &str, signal, active| AccessPoint { ssid: ssid.into(), signal, secure: true, active, known: active };
    NetworkState {
        wifi_device: true,
        wifi_enabled: true,
        primary: Primary::Wifi { ssid: "Home".into(), signal: 82 },
        access_points: vec![ap("Home", 82, true), ap("Café", 55, false), ap("Neighbour 5G", 30, false)],
        vpns: vec![Vpn { name: "Work".into(), active: false }],
    }
}

pub fn bluetooth() -> BluetoothState {
    let dev = |path: &str, name: &str, icon: &str, connected| Device {
        path: path.into(),
        name: name.into(),
        icon: icon.into(),
        connected,
    };
    BluetoothState {
        available: true,
        powered: true,
        devices: vec![
            dev("/hci0/dev_1", "Headphones", "audio-headphones", true),
            dev("/hci0/dev_2", "Keyboard", "input-keyboard", false),
        ],
    }
}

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
pub fn tray_items(count: usize) -> Vec<TrayItem> {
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

/// A GNOME wallpaper for the stage, when one is installed.
const WALLPAPER: &str = "/usr/share/backgrounds/gnome/adwaita-l.jxl";

pub fn fill(shell: &Shell) {
    if std::path::Path::new(WALLPAPER).exists() {
        let mut c = shell.config.get();
        c.background.image = WALLPAPER.into();
        shell.config.update(c);
    }
    let s = &shell.services;
    s.battery.state.set(battery());
    s.audio.state.set(audio());
    s.brightness.level.set(Some(0.8));
    s.power_profiles.active.set(Some("balanced".into()));
    s.niri.state.set(workspaces(4));
    s.network.state.set(network());
    s.bluetooth.state.set(bluetooth());
    s.tray.items.set(tray_items(3));
    // Two old notifications in the list, with no popup.
    for (summary, body) in [("Build finished", "cargo build took 12 s"), ("Meeting", "Stand-up in 10 minutes")] {
        s.notifications.add(notification(summary, body, false), false);
    }
    s.notifications.popup.set(None);
}
