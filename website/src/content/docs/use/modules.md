---
title: Modules
description: The features of nirikara. Each one can be turned off.
sidebar:
  order: 1
---

Each feature is a module. Turn modules on and off in **Settings > Modules**.
The change is immediate: the shell does not restart.

![The desktop: the island at the top, the workspaces on the left edge and the dock at the bottom.](../../../assets/shots/desktop.png)

## The island

| Module | What it adds |
|---|---|
| App Launcher | Opens apps from a search page in the island. |
| Notifications | Shows the apps' notifications in the island, and keeps them next to the calendar. |
| Calendar Events | The events of the selected day under the calendar, and a mark on days with events. Reads your calendars from `evolution-data-server`, so GNOME Online Accounts calendars show too. |
| Media Controls | While music or a video plays: its cover in the island, and a page with the controls. |
| Clipboard | Keeps what you copy and lets you paste it again. Entries can be pinned. |
| Emoji | A page to pick an emoji. It is copied, and typed in your window if `wtype` is installed. GTK apps also have their own picker on <kbd>Ctrl</kbd>+<kbd>.</kbd>. |
| System Monitor | A page with the system's load and busiest apps, and alerts when something goes wrong. While an alert holds, its icon stays in the island: memory, heat, disk or a busy app. Click it to open the page. |
| Keyboard Layout | The keyboard layout, like "EN", when niri has more than one. A click switches to the next one. The layouts are set in niri's config. |
| Battery | The battery icon and level. |
| Privacy | An icon after the clock while an app uses the microphone, a camera or a screen share. Point at it to see which apps. |
| Authentication Agent | Asks for your password in the island when an app needs admin rights. |
| Removable Drives | When you plug in a USB drive or SD card: a notification to open or eject it. An eject button while one is mounted. Needs UDisks2. |
| Thunderbolt | When you plug in a new Thunderbolt or USB4 device, like a dock: asks to allow it once or always. Needs `bolt`. |

![The calendar and notifications page of the island.](../../../assets/shots/calendar.png)

## Quick settings

| Module | What it adds |
|---|---|
| Network | Wi-Fi, Ethernet and VPN: an icon, tiles, and a page to pick a network. |
| Bluetooth | A tile, with a page to connect, pair and forget devices. |
| Sound | The volume and microphone sliders, the volume popup, and a page to pick sound devices. |
| Brightness | The brightness slider and popup. |
| Power Profiles | Switch between power saver, balanced and performance. |
| Dark Style | A Dark Style tile. |
| Screenshots | A screenshot of a region, the screen or a window, through niri. |
| Mirror | Shows one output on another, full screen, for presentations. Needs `wl-mirror`, and two outputs. |
| Power Menu | Lock, suspend, restart, log out and power off. Restart to the firmware setup or another system. |

![The quick settings: sliders for sound and brightness, and tiles.](../../../assets/shots/quick-settings.png)

## Around the screen

| Module | What it adds |
|---|---|
| Workspaces | The workspaces of each screen, in a wing on the left edge. Scroll on it to switch. It hides like the dock. |
| Window Title | The title of the window in view, with its app icon, in a wing on the top left. Each screen shows its own window. |
| System Tray | The apps' tray icons, in a wing on the top right. |
| Dock | Pinned and running apps at the bottom of the screen. Right-click an app to pin it. |
| [Background](../background/) | The wallpaper: an image, a color, or an animated background drawn on the GPU. |
| Sound Glow | A soft light at the bottom of the screen that moves with the sound. |
| Screen Lock | The lock screen, and locking when the computer is idle. |
