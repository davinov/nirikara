# niri-gtk-shell

A discreet desktop shell for [niri](https://github.com/YaLTeR/niri), in Rust
with GTK4 and libadwaita. It looks like GNOME and is built around a "dynamic island".

- **Island** (top center): the clock and the status icons (network, sound,
  battery). A click on the clock opens the calendar, a click on the icons opens
  quick settings. It grows to show volume and brightness
  changes and new notifications. It opens into quick settings, the calendar and
  notification list, the app launcher and the power menu.
- **Left wing**: workspaces of this monitor, as a vertical pill on the left edge, like niri's vertical list.
- **Right wing**: the system tray. Hidden when no app has a tray icon.
- **Floating or attached**: the pills float near the screen edges, or touch them
  ("Attached to Screen Edges" in the settings); the tray then sits in the top-right
  corner. Attached pills need the niri rules for `niri-gtk-shell-top`, `-left` and
  `-top-right` from `contrib/niri.kdl`, or their blur keeps round corners.
  Attached pills curve into the edge. niri blurs the whole surface, so a light blur
  haze shows in those curves. Set `blur false` in those three rules for clean curves.
- **Background**: an image and a color, from the shell's config ("Background" tab in
  the settings). It also shows, blurred, behind the workspaces in the overview, with the
  `niri-gtk-shell-backdrop` rule from `contrib/niri.kdl`.
- **Settings app**: `niri-gtk-shell-settings` edits the config file. The shell reloads it at once.
  It also sets dark style, the accent color (GNOME presets), fonts and text size for every
  GTK app. These are the GNOME settings, so GNOME and the shell share them.

## Layout

| Crate | What it holds |
|---|---|
| `crates/config` | The TOML config, shared by the shell and the settings app |
| `crates/core` | The framework: the island, quick settings and wings hosts, the module API, niri and dark style, shared widgets |
| `crates/modules` | The features, one folder each: `network/`, `bluetooth/`, `sound/`, `battery/`, `brightness/`, `power_profiles/`, `dark_style/`, `notifications/`, `launcher/`, `power/`, `workspaces/`, `tray/`, `background/` |
| `crates/shell` | The shell binary: starts the modules |
| `crates/settings` | The settings app |
| `crates/gallery` | The gallery: each component on fake data, for design work |

A module holds everything about one feature: its service, its status icon,
tile, island page or wing, its CSS, its settings rows, and its gallery knobs
and stories. It registers these pieces in a `Registry`; the hosts in `core`
place them. The order is the list in `crates/modules/src/lib.rs`.

To leave a module out, list its id in the config, or use the switches in the
settings app (Shell tab). A module that is off does not start at all, and the
shell restarts itself to apply a change:

```toml
[modules]
disabled = ["tray", "bluetooth"]
```

Services expose their state as an `Observable`. UI code subscribes to it.

## Requirements

GTK 4.20+, libadwaita 1.8+, gtk4-layer-shell, niri 26.04+ (for layer blur),
and at runtime: NetworkManager (`nmcli`), PipeWire (`wpctl`, `pactl`), UPower,
BlueZ, power-profiles-daemon, logind.

## Try it in a nested session

```sh
./scripts/nested.sh
```

This builds the shell and opens it in a niri window, with its own D-Bus
session, so it does not touch your real session or fight noctalia for
notifications and the tray. In that window, Mod is Alt:

| Keys | Action |
|---|---|
| Alt+Space | Launcher |
| Alt+S | Quick settings |
| Alt+N | Calendar and notifications |
| Alt+Escape | Power menu |
| Alt+Return | Terminal (`$TERMINAL`, or ghostty) |
| Alt+Shift+E | Quit |

An open panel closes with Escape, a click outside it, or the same key again.

Some things are still real: volume, brightness, Wi-Fi, Bluetooth, dark style and the
power buttons act on your machine.

## Gallery

A "storybook" for the shell: the real components, in a normal window, on fake data.

```sh
cargo run -p niri-gtk-shell-gallery
```

- Left: the stories (island idle, OSD, notifications, quick settings, calendar, launcher, power menu,
  settings window). Click one again to replay it.
- The settings window shows inside the preview, on fake storage: config changes apply live to the island,
  and GNOME settings (accent, fonts) go to a memory backend, not to your system.
- Right: knobs that change the fake data. "Hardware" has one section per part (battery,
  Wi-Fi, Bluetooth, sound, backlight, power profiles). Its switch removes the part, to see a
  machine without it. Its rows set the part's state, and follow the tiles and sliders.
- The style sheets (`crates/core/src/style.css` and each module's `style.css`) reload on each save. `GTK_DEBUG=interactive` opens the GTK Inspector.
- The services run in fake mode: nothing touches your system, so it is safe in your real session.
  The tiles and sliders change the fake data only.
- No blur: only the compositor can blur. Tray icons are fake: their clicks reach no app.

## Install

```sh
cargo install --path crates/shell --root ~/.local
cargo install --path crates/settings --root ~/.local
cp contrib/niri.kdl ~/.config/niri/niri-gtk-shell.kdl   # then include it from config.kdl
cp contrib/niri-gtk-shell.service ~/.config/systemd/user/
systemctl --user daemon-reload
```

## Switching with noctalia

Both services conflict, so starting one stops the other:

```sh
systemctl --user start niri-gtk-shell   # try it (stops noctalia)
systemctl --user start noctalia         # back to noctalia
```

To make it the default at login: `systemctl --user disable noctalia && systemctl --user enable niri-gtk-shell`.

## Commands

`niri-gtk-shell` starts the shell. The running shell has one action per page:
`launcher`, `quick-settings`, `calendar`, `power-menu`, and `quit`.

For keybinds, call them over D-Bus. It takes about 10 ms:

```sh
gapplication action dev.nirigtk.Shell launcher
```

`niri-gtk-shell launcher` does the same, but starts a new process first (about 75 ms).

## Not done yet

- Bluetooth pairing (pair with `bluetoothctl` or Blueman; connecting paired devices works).
- Lock screen: the lock button runs `commands.lock` (default `loginctl lock-session`),
  which needs a locker (swaylock, hyprlock...) listening, e.g. through swayidle.
- Dark style and accent: they set the GNOME `color-scheme` and `accent-color`. Apps
  follow them, unless a `~/.config/gtk-4.0/gtk.css` (noctalia writes one) forces fixed colors.
- Custom accent colors: GNOME only has presets, so a custom color needs a `gtk.css` override.
- Audio output device choice, media controls, wallpaper.
