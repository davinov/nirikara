---
title: Install
description: Install nirikara, start it with niri, and take your first steps.
sidebar:
  order: 1
---

On Arch Linux, install the `nirikara-git` package. Elsewhere, the install script
builds nirikara for your user, in `~/.local`: it never needs sudo, and you can
remove it in one minute.

## Requirements

| You need | For |
| --- | --- |
| niri 26.04 or newer | Everything |
| GTK 4.22+, libadwaita 1.9+, gtk4-layer-shell 1.3+ | Everything |
| A Rust toolchain | Building nirikara. The Arch package does not need it |
| NetworkManager | Wi-Fi, VPN |
| PipeWire with its PulseAudio server, WirePlumber | Sound, media, the sound glow |
| UPower | Battery |
| BlueZ | Bluetooth |
| power-profiles-daemon | Power modes |

Optional:

| Install | To get |
| --- | --- |
| `wl-clipboard` | Clipboard history, emoji picker |
| `wtype` | The emoji picker types the emoji in your window, not only copies it |
| `fprintd` | Fingerprint unlock |
| `evolution-data-server` | Calendar events |
| `udisks2` | Removable drives |
| `bolt` | Asks before a Thunderbolt or USB4 device connects |
| `pacman-contrib` (Arch) | The System Updates plugin |
| `xdg-terminal-exec` | The System Updates, Failed Units and Containers plugins, to open your default terminal |
| `docker` or `podman` | The Containers plugin. For Podman, run `systemctl --user enable --now podman.socket` |

To build from source on Arch Linux:

```sh
sudo pacman -S --needed rust gtk4 libadwaita gtk4-layer-shell networkmanager dnsmasq \
  pipewire-pulse wireplumber upower bluez power-profiles-daemon wl-clipboard
```

## Arch Linux

nirikara has its own pacman repository, for x86_64. Its packages are signed.
First, trust the key:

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

Then install nirikara:

```sh
sudo pacman -Syu nirikara-git
```

The package follows the main branch. It updates with the rest of your system.

To build the package yourself, or on aarch64, run this from a clone of the
repository:

```sh
cd contrib/arch
makepkg -si
```

It installs the shell, the settings app, the lock screen, both plugins, the
systemd unit and the PAM service of the lock screen. Then add these lines at
the end of your niri config (`~/.config/niri/config.kdl`):

```kdl
include "/usr/share/nirikara/niri.kdl"
include optional=true "nirikara-binds.kdl"
```

and follow steps 3 and 4 below. For fingerprint unlock, see [below](#lock-screen-and-fingerprint).

## Quick start

To build from source on any distribution.

**1. Clone the repository, and run the install script from it.**

```sh
scripts/install.sh
```

The build takes a few minutes the first time. At the end, the script prints
what is left to do. Run it again later to update.

**2. Add two lines at the end of your niri config** (`~/.config/niri/config.kdl`):

```kdl
include optional=true "nirikara.kdl"
include optional=true "nirikara-binds.kdl"
```

The first file sets how the glass blurs and keeps the wallpaper in the overview. The
second one holds the shell's shortcuts. The settings app writes it.

**3. Stop what nirikara replaces.** Remove their `spawn-at-startup` lines from
your niri config, or turn off their services:

- your bar or shell (Waybar, noctalia…);
- your notification daemon (mako, dunst…);
- your polkit agent, unless you turn off nirikara's.

Two of them would fight over the tray, the notifications or the admin prompts.

**4. Start nirikara.**

```sh
systemctl --user enable --now nirikara
```

It starts now, and with niri from now on. If something goes wrong, see
[Troubleshooting](../troubleshooting/).

## First steps

- Press <kbd>Mod</kbd>+<kbd>Space</kbd> to open the app launcher. Type to search.
- Click the status icons in the island (network, sound, battery), or press
  <kbd>Mod</kbd>+<kbd>S</kbd>, to open the quick settings.
- Click the clock, or press <kbd>Mod</kbd>+<kbd>N</kbd>, for the calendar and
  your notifications.
- Press <kbd>Mod</kbd>+<kbd>,</kbd> to open the settings app. Each feature is a
  module there: turn off the ones you don't want.
- See every [default shortcut](../../use/shortcuts/).

## Lock screen and fingerprint

The lock screen works as it is, with your password. For a lock screen with its
own PAM rules, or with a fingerprint reader, copy the PAM files. The install
script prints the exact commands:

```sh
sudo install -m644 contrib/pam.d/nirikara-lock /etc/pam.d/
sudo install -m644 contrib/pam.d/nirikara-lock-fingerprint /etc/pam.d/
```

The Arch package installs the first one. For the fingerprint, install `fprintd`
and run:

```sh
sudo install -m644 /usr/share/nirikara/pam.d/nirikara-lock-fingerprint /etc/pam.d/
```

## Uninstall

With the Arch package:

```sh
systemctl --user disable --now nirikara
sudo pacman -R nirikara-git
```

With the install script:

```sh
systemctl --user disable --now nirikara
rm ~/.local/bin/nirikara ~/.local/bin/nirikara-settings ~/.local/bin/nirikara-lock
rm ~/.config/systemd/user/nirikara.service
rm ~/.local/share/applications/dev.nirikara.Settings.desktop
rm ~/.local/share/icons/hicolor/scalable/apps/dev.nirikara.Shell.svg
rm ~/.local/share/icons/hicolor/symbolic/apps/dev.nirikara.Shell-symbolic.svg
rm ~/.local/share/icons/hicolor/scalable/status/nirikara-memory-symbolic.svg
rm ~/.local/share/icons/hicolor/scalable/status/nirikara-hot-symbolic.svg
rm ~/.local/share/icons/hicolor/scalable/status/nirikara-busy-symbolic.svg
rm -r ~/.local/share/nirikara
rm ~/.config/niri/nirikara.kdl ~/.config/niri/nirikara-binds.kdl
systemctl --user daemon-reload
```

In both cases, remove the two `include` lines from your niri config. Your settings stay in
`~/.config/nirikara/`: delete that folder too to remove them. If you copied the
PAM files, remove `/etc/pam.d/nirikara-lock*` with sudo.
