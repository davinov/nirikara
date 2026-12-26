<h1 align="center"><img src="contrib/icons/hicolor/scalable/apps/dev.nirikara.Shell.svg" width="128" alt=""><br>nirikara</h1>
<p align="center">A discreet desktop shell for <a href="https://github.com/YaLTeR/niri">niri</a>, written in Rust with GTK4 and libadwaita.<br>It looks like GNOME and is built around a dynamic island.</p>

## An opinionated shell

I made nirikara to my taste: one look, close to GNOME, with few options to
change it. You can turn each feature off, pick the colors and the
background, and add plugins, but not restyle or rearrange the shell. If you
want a shell you can shape at will, other niri shells will suit you better.

## Features

- **Island**: clock, status icons, notifications, and pages for quick settings,
  the calendar, the launcher, the clipboard, media, the system monitor and the power menu.
- **Wings**: workspaces on the left edge, the system tray in the top-right corner.
- **Dock**: pinned and running apps. It hides when a window has the focus.
- **Glass**: blurred panes, or solid black ones. They float, or attach to the screen edges.
- **Background**: an image, or an animated background drawn on the GPU.
- **Lock screen**, with fingerprint support and notifications.
- **Polkit agent**, screen and sound recording, sound glow, and more.
- **Settings app**, which also sets GNOME's style, accent color and fonts.
- **Modules and plugins**: each feature can be turned off. Plugins load from
  files ([the plugin docs](website/src/content/docs/plugins/)).

## Requirements

- niri 26.04 or newer
- GTK 4.22+, libadwaita 1.9+, gtk4-layer-shell
- NetworkManager, PipeWire, UPower, BlueZ, power-profiles-daemon
- Optional: `wl-clipboard` (clipboard history), `wl-mirror` (mirror an output), `evolution-data-server` (calendar events),
  `udisks2` (removable drives), `bolt` (Thunderbolt and USB4 devices),
  `yubikey-touch-detector` (security key touch)

## Install

On Arch Linux (x86_64), trust the key of nirikara's package repository:

```sh
curl -fLO https://github.com/davinov/nirikara/releases/download/repo/nirikara.asc
sudo pacman-key --add nirikara.asc
sudo pacman-key --lsign-key 3D94A0BC860ACEF49380612D6853C3DB3BA42AEF
```

Add the repository at the end of `/etc/pacman.conf`:

```ini
[nirikara]
SigLevel = Required
Server = https://github.com/davinov/nirikara/releases/download/repo
```

Then run `sudo pacman -Syu nirikara-git`. Or build the package from a clone:

```sh
cd contrib/arch
makepkg -si
```

The package prints the last steps when it installs.

Elsewhere, from a clone:

```sh
scripts/install.sh
```

It installs nirikara for your user, in `~/.local`, without sudo. At the end, it
prints the last steps: two `include` lines for your niri config, and the
command to start the shell with niri.

## Try it first

```sh
scripts/nested.sh
```

This runs the shell in a niri window, apart from your session. Mod is Alt there:
Alt+Space opens the launcher, Alt+S quick settings, Alt+Shift+E quits.

## Develop

```sh
cargo run -p nirikara-gallery
```

The gallery shows each component on fake data. Style sheets reload on save.

- `crates/core`: the island, the wings and the module API
- `crates/modules`: one folder per feature
- `crates/settings`, `crates/lock`, `crates/gallery`: the other apps
- `plugins/`: example plugins

## If the lock screen crashes

niri keeps the screens locked. Go to another TTY (Ctrl+Alt+F3), log in, and run:

```sh
WAYLAND_DISPLAY=wayland-1 nirikara-lock
```

## License

GPL-3.0-or-later, like niri. See [LICENSE](LICENSE).
