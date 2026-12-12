# niri-gtk-shell — plan

A discreet desktop shell for niri, written in Rust with GTK4 + libadwaita.
It replaces noctalia. The look follows GNOME. The main element is a "dynamic island".

## Design

- One pill at the top center of each output: the **island**.
  - Idle: clock, plus a few small status icons (battery, network, sound).
  - It grows on events: volume/brightness OSD, new notification, media.
  - Click: it expands into the **quick settings** panel.
- Optional small "wings" on each side of the island: workspaces (left), tray (right).
- No full-width bar. Windows use the whole screen except the island height.
- Blur comes from niri, not from GTK: the shell draws a semi-transparent
  background, and a niri `layer-rule` adds `background-effect { blur true }`
  on our layer namespaces (niri 26.04 already supports this; your config uses it on windows).
- Colors and widgets come from libadwaita, so light/dark mode follows the system.

## Stack

| Need | Choice |
|---|---|
| UI | `gtk4`, `libadwaita` crates |
| Layer surfaces | `gtk4-layer-shell` crate (system lib 1.3.0 is installed) |
| niri (workspaces, focused window, outputs) | `niri-ipc` crate |
| D-Bus | `zbus` |
| Config | TOML in `~/.config/niri-gtk-shell/config.toml`, `serde` + `toml` |
| Commands from keybinds | `gio::Application` actions over D-Bus: `niri-gtk-shell launcher` calls the running instance. No custom IPC. |

## Data sources (all already running on this machine)

| Feature | Source |
|---|---|
| Time | `glib::DateTime` + timer |
| Battery | UPower (D-Bus) |
| Power profiles | power-profiles-daemon (D-Bus) |
| Brightness | read `/sys/class/backlight`, write with logind `Session.SetBrightness` (no root, no udev rule) |
| Wi-Fi, VPN | NetworkManager (D-Bus) |
| Bluetooth | BlueZ (D-Bus) |
| Sound | PipeWire through `libpulse-binding` (pipewire-pulse). Fallback: `wpctl` subprocess |
| Power off / reboot / suspend / lock | logind (D-Bus); lock calls a configurable command (e.g. `swaylock`) |
| Light/dark | GSettings `org.gnome.desktop.interface color-scheme`; the portal forwards it to apps |
| Notifications | We own `org.freedesktop.Notifications` (zbus server) |
| Tray | StatusNotifierItem watcher + host (`system-tray` crate, used by ironbar) |
| Apps for launcher | `gio::AppInfo::all()` + simple fuzzy match |

## Milestones

Status (2026-12-12): milestones 0 to 6 are built and tested in a nested niri.
Milestone 7 is prepared (`contrib/`) but not applied: noctalia stays as the backup.

Changes from the first plan:
- The wings sit in the top corners, one surface per pill, so the blur stays inside the pills.
- NetworkManager is read through `nmcli`, sound through `wpctl`/`pactl`: much less code than D-Bus.
- Open panels close on a click outside through an invisible full-screen surface.

Each milestone is usable on its own. We stop and test on niri after each one.

0. **Skeleton** — cargo project, one layer surface per output, island pill with clock,
   CSS, niri layer-rule for blur. Run it next to noctalia to compare.
1. **Status** — battery, network, sound, brightness icons in the island.
   OSD: the island grows when volume or brightness changes.
2. **Quick settings** — island expands into a panel: volume and brightness sliders,
   Wi-Fi / Bluetooth / VPN toggles with lists, power profile, dark mode toggle, power menu.
3. **Notifications** — daemon, popups inside the island, history in quick settings, do-not-disturb.
4. **Launcher** — `niri-gtk-shell launcher` opens a centered search with keyboard focus.
5. **Tray** — SNI icons and menus in the right wing.
6. **Settings app** — an `adw::PreferencesWindow` that edits the TOML config.
   The shell reloads the file when it changes.
7. **Switch over** — a systemd user unit that conflicts with `noctalia.service`, so both stay installed.

## Known hard parts

- Closing a panel on click outside: layer shell has no such event. Plan: a fullscreen
  transparent layer surface behind the open panel catches the click.
- Keyboard focus: launcher needs `KeyboardMode::Exclusive`, panels `OnDemand`.
- Island resize animation: the layer surface size changes with the content;
  we animate the content and keep a fixed exclusive zone.
- Multi-monitor: one island per output, follow hotplug via `gdk::Display` monitors.

## Out of scope for now

Wallpaper, lock screen, clipboard history, media player controls, desktop widgets,
calendar events. We can add them after milestone 7.

## Decisions

- Workspaces in the left wing: yes.
- One island per output. Popups and OSD show on the focused output only.
