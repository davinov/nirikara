---
title: Plugins
description: Add features to nirikara without rebuilding it.
sidebar:
  order: 1
  label: Overview
---

A plugin is a module that the shell loads from files. You can add one without
rebuilding the shell. Plugins are loaded with [libpeas](https://gitlab.gnome.org/GNOME/libpeas).

## The plugins that come with nirikara

| Plugin | What it does | Needs |
|---|---|---|
| System Updates | An island badge with the number of pending updates, from pacman, the AUR (paru or yay), Flatpak, firmware (fwupd) or your own commands. It starts with the tools you have installed. A click opens a page with each source's count: update one source, or all of them, in your default terminal. | `checkupdates` (pacman-contrib) for pacman, `fwupd` for firmware, `xdg-terminal-exec` |
| Failed Units | A quiet warning in the island when a systemd unit has failed, of the system or of your user. A click opens a page with the failed units: restart one, or read its logs in your default terminal. A system unit may ask for your password. | systemd, `xdg-terminal-exec` |
| KDE Connect | Your phone in quick settings, and a page to ring it, send it the clipboard or browse its files. Its battery shows in the island when it is low. | `kdeconnectd`, with a paired phone |
| AI Usage | How much of your AI plans is left, next to the tray. It turns orange, then red, near a limit. A click shows each limit and when it resets. Claude, Codex, Copilot, Cursor, Z.ai, Mistral, DeepSeek and more, through [ai-usagebar](https://github.com/akitaonrails/ai-usagebar). | `~/.config/ai-usagebar/config.toml`: nothing is fetched until it exists. Its page in Settings creates it. |
| Password Manager | Types a login in the focused app, like autofill on a phone. Press Super+P: a page lists your logins, the ones for the focused app or web page first. A pick types the username, Tab and the password. Its menu (Shift+Enter) copies one field instead, like a one-time code: the clipboard clears after 30 s. Proton Pass for now. | [`pass-cli`](https://protonpass.github.io/pass-cli/), logged in with `pass-cli login`, and `wtype` |
| Weather | The weather now and in the next hours, under the calendar, like GNOME. Data from [Open-Meteo](https://open-meteo.com), with no key. | A city, on its page in Settings (`[plugins.weather] city = "Paris"`). Nothing is fetched until it is set. `curl`. |
| Containers | Your running Docker and Podman containers, next to the tray, with how many run; a click opens a page with each one's image, state and ports. Stop or restart one, or follow its logs in your default terminal. It hides when no container runs. | Docker (`/var/run/docker.sock`) or rootless Podman with `systemctl --user enable --now podman.socket`. `xdg-terminal-exec` for the logs. |

`scripts/install.sh` and the Arch package install all of them.

## Install a plugin

Each plugin is a folder with a `.plugin` file and its library. The shell looks in:

1. the folders in `$NIRIKARA_PLUGINS` (separated by `:`), for development;
2. `~/.local/share/nirikara/plugins/`;
3. `/usr/lib/nirikara/plugins/`.

For example, to install the System Updates plugin by hand:

```sh
cargo build --release -p nirikara-plugin-updates
mkdir -p ~/.local/share/nirikara/plugins/updates
cp plugins/updates/updates.plugin target/release/libupdates.so ~/.local/share/nirikara/plugins/updates/
```

Restart the shell to find a new plugin.

## Turn a plugin on or off

Each plugin is a module. It shows in **Settings > Modules**, and turns on and off
at once, like a built-in module. In the config file, its id is `plugin.<name>`:

```toml
[modules]
disabled = ["plugin.kdeconnect"]
```

## Options

A plugin can have options. They show on its page in the settings app, and live
in the shell's config file, in the plugin's own table:

```toml
[[plugins.updates.sources]]
name = "pacman"
check = "checkupdates"            # prints one line per update
update = "sudo pacman -Syu"       # runs in your default terminal

[[plugins.updates.sources]]
name = "Flatpak"
check = "flatpak remote-ls --updates --columns=application"
update = "flatpak update"
```

## Write your own

See [Your first plugin](../first-plugin/), then the [API reference](../api/).
